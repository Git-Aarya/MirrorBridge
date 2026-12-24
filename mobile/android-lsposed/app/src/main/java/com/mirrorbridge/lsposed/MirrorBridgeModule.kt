package com.mirrorbridge.lsposed

import com.mirrorbridge.lsposed.hooks.AudioRecordHook
import com.mirrorbridge.lsposed.hooks.AudioTrackHook
import com.mirrorbridge.lsposed.hooks.Camera2Hook
import com.mirrorbridge.lsposed.ipc.IpcBridgeClient
import de.robv.android.xposed.IXposedHookLoadPackage
import de.robv.android.xposed.XposedBridge
import de.robv.android.xposed.callbacks.XC_LoadPackage

/**
 * LSPosed / Xposed entry point for MirrorBridge.
 *
 * Loaded inside scoped AI voice/vision apps (default: Google / Gemini Live, Gemini standalone,
 * ChatGPT) to register:
 * 1. Background local IPC client (`127.0.0.1:7879`)
 * 2. Virtual Camera2 / Camera1 surface frame hook (`Camera2Hook`)
 * 3. `AudioRecord` PC headset mic injection hook (`AudioRecordHook`)
 * 4. `AudioTrack` AI voice intercept & local-mute hook (`AudioTrackHook`)
 */
class MirrorBridgeModule : IXposedHookLoadPackage {

    override fun handleLoadPackage(lpparam: XC_LoadPackage.LoadPackageParam) {
        val pkg = lpparam.packageName ?: return
        val proc = lpparam.processName ?: pkg

        if (shouldSkipPackage(pkg, proc)) {
            return
        }

        safeLog("Initializing MirrorBridge LSPosed hooks in package=$pkg process=$proc")

        try {
            IpcBridgeClient.start(pkg)
        } catch (t: Throwable) {
            safeLog("Failed to start IPC bridge client in $pkg: ${t.javaClass.simpleName}: ${t.message}")
        }

        try {
            Camera2Hook.install(lpparam)
        } catch (t: Throwable) {
            safeLog("Failed to install Camera2Hook in $pkg: ${t.javaClass.simpleName}: ${t.message}")
        }

        try {
            AudioRecordHook.install()
        } catch (t: Throwable) {
            safeLog("Failed to install AudioRecordHook in $pkg: ${t.javaClass.simpleName}: ${t.message}")
        }

        try {
            AudioTrackHook.install()
        } catch (t: Throwable) {
            safeLog("Failed to install AudioTrackHook in $pkg: ${t.javaClass.simpleName}: ${t.message}")
        }
    }

    companion object {
        private val SKIPPED_PACKAGES = setOf(
            "com.mirrorbridge.android",
            "com.mirrorbridge.lsposed",
            "android",
            "com.android.systemui"
        )

        internal fun shouldSkipPackage(packageName: String, processName: String): Boolean {
            if (packageName in SKIPPED_PACKAGES) return true
            if (processName == "system_server" || processName == "android") return true
            return false
        }

        private fun safeLog(message: String) {
            try {
                XposedBridge.log("[MirrorBridge] $message")
            } catch (_: Throwable) {
            }
        }
    }
}
