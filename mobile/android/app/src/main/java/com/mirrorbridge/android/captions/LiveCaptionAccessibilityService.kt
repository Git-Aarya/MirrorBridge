package com.mirrorbridge.android.captions

import android.accessibilityservice.AccessibilityService
import android.accessibilityservice.AccessibilityServiceInfo
import android.content.ComponentName
import android.content.Context
import android.provider.Settings
import android.view.accessibility.AccessibilityEvent
import android.view.accessibility.AccessibilityNodeInfo
import com.mirrorbridge.android.MirrorBridgeApp
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import java.util.concurrent.atomic.AtomicLong

data class LiveCaptionRelayState(
    val serviceConnected: Boolean = false,
    val lastCaption: String = "",
    val lastSourcePackage: String = "",
    val sentCount: Long = 0L
)

/**
 * Pure-JVM helper for extracting the active live spoken caption from raw UI text nodes
 * while discarding Gemini/ChatGPT/Android chrome buttons and labels.
 */
object CaptionTextExtractor {

    val SUPPORTED_PACKAGES: Set<String> = setOf(
        "com.google.android.googlequicksearchbox",
        "com.google.android.apps.bard",
        "com.openai.chatgpt",
        "com.google.android.as",
        "com.samsung.android.captions"
    )

    private val IGNORED_UI_LABELS: Set<String> = setOf(
        "gemini",
        "gemini live",
        "chatgpt",
        "live",
        "live caption",
        "live captions",
        "captions",
        "captions on",
        "captions off",
        "end",
        "stop",
        "pause",
        "resume",
        "hold",
        "mute",
        "unmute",
        "mic",
        "microphone",
        "camera",
        "video",
        "share screen",
        "stop sharing",
        "screen sharing",
        "sharing screen",
        "listening",
        "listening...",
        "thinking",
        "thinking...",
        "connecting",
        "connecting...",
        "speaking",
        "settings",
        "close",
        "cancel",
        "dismiss",
        "ask gemini",
        "message chatgpt",
        "type a message",
        "switch camera",
        "turn off captions",
        "turn on captions",
        "more options",
        "back",
        "navigate up",
        "search"
    )

    private val TIMESTAMP_REGEX = Regex("^\\d{1,2}:\\d{2}(:\\d{2})?(\\s?[AaPp][Mm])?$")

    fun isUsefulCaptionCandidate(raw: String): Boolean {
        val text = normalizeWhitespace(raw)
        if (text.length < 6) return false
        val lower = text.lowercase()
        if (lower in IGNORED_UI_LABELS) return false
        if (TIMESTAMP_REGEX.matches(text)) return false
        // Require at least two words or a sentence punctuation mark to avoid single-button chrome
        val hasMultipleWords = text.contains(' ')
        if (!hasMultipleWords && text.length < 18) return false
        return true
    }

    /**
     * Picks the best active spoken text from collected node strings and trims overly long
     * transcripts down to the active trailing phrase (<= 220 chars) for clean subtitle display.
     */
    fun extractBestCaption(candidates: List<String>): String? {
        val filtered = candidates
            .map(::normalizeWhitespace)
            .filter(::isUsefulCaptionCandidate)
            .distinct()
        if (filtered.isEmpty()) return null

        // Prefer the longest candidate (spoken transcript box) rather than short headers/chips
        val best = filtered.maxByOrNull { it.length } ?: return null
        return tailWindow(best, maxChars = 220)
    }

    /**
     * Returns true when [next] continues streaming onto [previous] (so desktop updates in-place)
     * versus starting a brand-new caption turn.
     */
    fun isStreamingContinuation(previous: String, next: String): Boolean {
        if (previous.isEmpty()) return false
        if (next.startsWith(previous) || previous.startsWith(next)) return true
        // Sliding tail window overlap check (e.g. last 24 chars of previous appear inside next)
        val overlapProbe = if (previous.length > 24) previous.takeLast(24) else previous
        return overlapProbe.length >= 12 && next.contains(overlapProbe)
    }

    fun tailWindow(text: String, maxChars: Int = 220): String {
        if (text.length <= maxChars) return text
        val cut = text.length - maxChars
        val nextSpace = text.indexOf(' ', startIndex = cut)
        return if (nextSpace in cut until (text.length - 12)) {
            text.substring(nextSpace + 1).trim()
        } else {
            text.substring(cut).trim()
        }
    }

    private fun normalizeWhitespace(input: String): String {
        return input.replace(Regex("\\s+"), " ").trim()
    }
}

/**
 * Opt-in AccessibilityService that reads exact live caption/transcript text directly from
 * Gemini Live, ChatGPT Live, and Android/Samsung Live Caption windows (ZERO speech-to-text)
 * and forwards it over the active MirrorBridge WebSocket to the minimal PC floating overlay.
 *
 * Scoped strictly to AI & Live Caption packages; ignores passwords and all other apps.
 */
class LiveCaptionAccessibilityService : AccessibilityService() {

    private var lastSentText: String = ""
    private var lastSentAtMs: Long = 0L
    private val sentCounter = AtomicLong(0L)

    override fun onServiceConnected() {
        super.onServiceConnected()
        serviceInfo = serviceInfo?.apply {
            flags = flags or
                AccessibilityServiceInfo.FLAG_RETRIEVE_INTERACTIVE_WINDOWS or
                AccessibilityServiceInfo.FLAG_INCLUDE_NOT_IMPORTANT_VIEWS
        }
        _state.value = _state.value.copy(serviceConnected = true)
    }

    override fun onAccessibilityEvent(event: AccessibilityEvent?) {
        if (event == null) return
        val pkg = event.packageName?.toString().orEmpty()
        if (pkg !in CaptionTextExtractor.SUPPORTED_PACKAGES) return

        val now = System.currentTimeMillis()
        if (now - lastSentAtMs < MIN_EMIT_INTERVAL_MS) return

        val candidates = ArrayList<String>(16)

        // 1. Collect text directly from the triggering event payload if present
        for (cs in event.text) {
            if (!cs.isNullOrBlank()) candidates.add(cs.toString())
        }

        // 2. Inspect interactive windows belonging to the target AI / Live Caption package
        val activeWindows = runCatching { windows }.getOrNull().orEmpty()
        for (win in activeWindows) {
            val root = runCatching { win.root }.getOrNull() ?: continue
            try {
                val rootPkg = root.packageName?.toString().orEmpty()
                if (rootPkg in CaptionTextExtractor.SUPPORTED_PACKAGES) {
                    collectTextNodes(root, candidates, depth = 0)
                }
            } finally {
                @Suppress("DEPRECATION")
                runCatching { root.recycle() }
            }
        }

        // 3. Fallback to event source subtree if interactive window list returned nothing
        if (candidates.isEmpty()) {
            val source = runCatching { event.source }.getOrNull()
            if (source != null) {
                try {
                    collectTextNodes(source, candidates, depth = 0)
                } finally {
                    @Suppress("DEPRECATION")
                    runCatching { source.recycle() }
                }
            }
        }

        val best = CaptionTextExtractor.extractBestCaption(candidates) ?: return
        if (best == lastSentText) return

        val isContinuation = CaptionTextExtractor.isStreamingContinuation(lastSentText, best)
        val app = application as? MirrorBridgeApp ?: return

        // If starting a brand-new spoken sentence/turn, finalize the previous line first
        if (!isContinuation && lastSentText.isNotEmpty()) {
            app.bridgeClient.sendCaption(text = lastSentText, speaker = "ai", isFinal = true)
        }

        if (app.bridgeClient.sendCaption(text = best, speaker = "ai", isFinal = false)) {
            lastSentText = best
            lastSentAtMs = now
            val count = sentCounter.incrementAndGet()
            _state.value = LiveCaptionRelayState(
                serviceConnected = true,
                lastCaption = best,
                lastSourcePackage = pkg,
                sentCount = count
            )
        }
    }

    override fun onInterrupt() = Unit

    override fun onDestroy() {
        _state.value = _state.value.copy(serviceConnected = false)
        super.onDestroy()
    }

    private fun collectTextNodes(
        node: AccessibilityNodeInfo,
        out: MutableList<String>,
        depth: Int
    ) {
        if (depth > MAX_TREE_DEPTH || out.size >= MAX_CANDIDATES) return
        if (node.isPassword) return

        val text = node.text?.toString()
        if (!text.isNullOrBlank() && !node.isEditable) {
            out.add(text)
        }

        val childCount = node.childCount
        for (i in 0 until childCount) {
            val child = runCatching { node.getChild(i) }.getOrNull() ?: continue
            try {
                collectTextNodes(child, out, depth + 1)
            } finally {
                @Suppress("DEPRECATION")
                runCatching { child.recycle() }
            }
        }
    }

    companion object {
        private const val MIN_EMIT_INTERVAL_MS = 85L
        private const val MAX_TREE_DEPTH = 14
        private const val MAX_CANDIDATES = 48

        private val _state = MutableStateFlow(LiveCaptionRelayState())
        val state: StateFlow<LiveCaptionRelayState> = _state.asStateFlow()

        fun isEnabledInSettings(context: Context): Boolean {
            val expected = ComponentName(context, LiveCaptionAccessibilityService::class.java)
                .flattenToString()
            val enabled = Settings.Secure.getString(
                context.contentResolver,
                Settings.Secure.ENABLED_ACCESSIBILITY_SERVICES
            ).orEmpty()
            return enabled.split(':').any { it.equals(expected, ignoreCase = true) }
        }
    }
}
