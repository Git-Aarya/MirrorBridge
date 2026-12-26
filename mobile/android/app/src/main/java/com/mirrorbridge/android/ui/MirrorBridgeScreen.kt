package com.mirrorbridge.android.ui

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.gestures.detectTransformGestures
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.HelpOutline
import androidx.compose.material.icons.automirrored.rounded.VolumeOff
import androidx.compose.material.icons.automirrored.rounded.VolumeUp
import androidx.compose.material.icons.rounded.AspectRatio
import androidx.compose.material.icons.rounded.Cast
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material.icons.rounded.Computer
import androidx.compose.material.icons.rounded.ContentCopy
import androidx.compose.material.icons.rounded.ExpandLess
import androidx.compose.material.icons.rounded.ExpandMore
import androidx.compose.material.icons.rounded.Fullscreen
import androidx.compose.material.icons.rounded.FullscreenExit
import androidx.compose.material.icons.rounded.GraphicEq
import androidx.compose.material.icons.rounded.Headphones
import androidx.compose.material.icons.rounded.LinkOff
import androidx.compose.material.icons.rounded.Mic
import androidx.compose.material.icons.rounded.MicOff
import androidx.compose.material.icons.rounded.PictureInPictureAlt
import androidx.compose.material.icons.rounded.QrCode2
import androidx.compose.material.icons.rounded.Refresh
import androidx.compose.material.icons.rounded.Security
import androidx.compose.material.icons.rounded.Usb
import androidx.compose.material.icons.rounded.VisibilityOff
import androidx.compose.material.icons.rounded.Wifi
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.OutlinedTextFieldDefaults
import androidx.compose.material3.Surface
import androidx.compose.material3.Switch
import androidx.compose.material3.SwitchDefaults
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalClipboardManager
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.mirrorbridge.android.audio.AudioBridgeState
import com.mirrorbridge.android.audio.AudioIsolationMode
import com.mirrorbridge.android.audio.PcMicAudioRouting
import com.mirrorbridge.android.captions.LiveCaptionRelayState
import com.mirrorbridge.android.ipc.IpcServerState
import com.mirrorbridge.android.network.ConnectionState
import com.mirrorbridge.android.network.DiscoveredDesktop
import com.mirrorbridge.android.network.StreamStats
import com.mirrorbridge.android.network.VideoFrame
import com.mirrorbridge.android.protocol.MirrorProtocol
import com.mirrorbridge.android.protocol.ParsedQrEndpoint
import com.mirrorbridge.android.ui.theme.StudioColors
import java.util.Locale

@Composable
fun MirrorBridgeScreen(
    connectionState: ConnectionState,
    videoFrame: VideoFrame?,
    shutterActive: Boolean,
    stats: StreamStats,
    discoveredDesktops: List<DiscoveredDesktop>,
    isDiscovering: Boolean,
    audioState: AudioBridgeState,
    ipcState: IpcServerState,
    captionRelayState: LiveCaptionRelayState,
    captionAccessibilityEnabled: Boolean,
    hostInput: String,
    portInput: String,
    pinInput: String,
    targetApp: String,
    isFullscreen: Boolean,
    isInPipMode: Boolean,
    onHostChange: (String) -> Unit,
    onPortChange: (String) -> Unit,
    onPinChange: (String) -> Unit,
    onConnectUsb: () -> Unit,
    onConnectLan: () -> Unit,
    onSelectDiscovered: (DiscoveredDesktop) -> Unit,
    onApplyQrEndpoint: (ParsedQrEndpoint) -> Unit,
    onRefreshDiscovery: () -> Unit,
    onDisconnect: () -> Unit,
    onToggleFullscreen: () -> Unit,
    onEnterPip: () -> Unit,
    onStartAudioBridge: () -> Unit,
    onStopAudioBridge: () -> Unit,
    onToggleAudioMute: () -> Unit,
    onSelectIsolationMode: (AudioIsolationMode) -> Unit,
    onUpdatePcMicPlayback: (Boolean, PcMicAudioRouting) -> Unit,
    onSelectTargetApp: (String) -> Unit,
    onOpenAccessibilitySettings: () -> Unit
) {
    var aspectFill by rememberSaveable { mutableStateOf(false) }

    // Pure edge-to-edge video/shutter view in Android Picture-in-Picture mode
    if (isInPipMode) {
        Box(
            modifier = Modifier
                .fillMaxSize()
                .background(Color.Black),
            contentAlignment = Alignment.Center
        ) {
            PcVideoSurface(
                videoFrame = videoFrame,
                shutterActive = shutterActive,
                connectionState = connectionState,
                aspectFill = aspectFill,
                enableGestures = false,
                compact = true,
                modifier = Modifier.fillMaxSize()
            )
        }
        return
    }

    // Immersive Fullscreen PC Viewer mode (ideal for Android 14+ Single-App Screen Share)
    if (isFullscreen) {
        FullscreenViewerOverlay(
            connectionState = connectionState,
            videoFrame = videoFrame,
            shutterActive = shutterActive,
            stats = stats,
            audioState = audioState,
            aspectFill = aspectFill,
            onToggleAspectFill = { aspectFill = !aspectFill },
            onExitFullscreen = onToggleFullscreen,
            onEnterPip = onEnterPip,
            onToggleAudioMute = onToggleAudioMute
        )
        return
    }

    var showQrDialog by remember { mutableStateOf(false) }
    var guideExpanded by rememberSaveable { mutableStateOf(false) }

    Surface(
        modifier = Modifier.fillMaxSize(),
        color = StudioColors.ObsidianBg
    ) {
        Column(
            modifier = Modifier
                .fillMaxSize()
                .statusBarsPadding()
                .navigationBarsPadding()
                .verticalScroll(rememberScrollState())
                .padding(horizontal = 14.dp, vertical = 12.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp)
        ) {
            // 1. Studio Header + Live Telemetry
            StudioTopHeader(
                connectionState = connectionState,
                stats = stats,
                shutterActive = shutterActive,
                onDisconnect = onDisconnect
            )

            // 2. Live PC Screen Viewer Card
            ScreenViewerCard(
                connectionState = connectionState,
                videoFrame = videoFrame,
                shutterActive = shutterActive,
                stats = stats,
                aspectFill = aspectFill,
                onToggleAspectFill = { aspectFill = !aspectFill },
                onEnterFullscreen = onToggleFullscreen,
                onEnterPip = onEnterPip
            )

            // 3. Connection Console (1-tap USB ADB, Discovered LAN PCs, Manual + QR URI)
            ConnectionConsoleCard(
                connectionState = connectionState,
                discoveredDesktops = discoveredDesktops,
                isDiscovering = isDiscovering,
                hostInput = hostInput,
                portInput = portInput,
                pinInput = pinInput,
                onHostChange = onHostChange,
                onPortChange = onPortChange,
                onPinChange = onPinChange,
                onConnectUsb = onConnectUsb,
                onConnectLan = onConnectLan,
                onSelectDiscovered = onSelectDiscovered,
                onRefreshDiscovery = onRefreshDiscovery,
                onOpenQrDialog = { showQrDialog = true }
            )

            // 4. YouTube-Isolated Audio Bridge & LSPosed Root IPC Console
            AudioIsolationCard(
                audioState = audioState,
                ipcState = ipcState,
                targetApp = targetApp,
                onStartAudioBridge = onStartAudioBridge,
                onStopAudioBridge = onStopAudioBridge,
                onToggleMute = onToggleAudioMute,
                onSelectIsolationMode = onSelectIsolationMode,
                onUpdatePcMicPlayback = onUpdatePcMicPlayback,
                onSelectTargetApp = onSelectTargetApp
            )

            // 4b. Zero-STT Live AI Text Sync -> PC Floating Overlay
            LiveCaptionRelayCard(
                relayState = captionRelayState,
                enabledInSettings = captionAccessibilityEnabled,
                onOpenAccessibilitySettings = onOpenAccessibilitySettings
            )

            // 5. Concise Pairing Guide for Gemini Live / ChatGPT
            PairingGuideCard(
                expanded = guideExpanded,
                onToggleExpanded = { guideExpanded = !guideExpanded }
            )

            Spacer(modifier = Modifier.height(8.dp))
        }
    }

    if (showQrDialog) {
        QrUriImportDialog(
            onDismiss = { showQrDialog = false },
            onParsed = { endpoint ->
                showQrDialog = false
                onApplyQrEndpoint(endpoint)
            }
        )
    }
}

@Composable
private fun StudioTopHeader(
    connectionState: ConnectionState,
    stats: StreamStats,
    shutterActive: Boolean,
    onDisconnect: () -> Unit
) {
    val isConnected = connectionState is ConnectionState.Connected
    val dotColor = when {
        shutterActive && isConnected -> StudioColors.CrimsonAlert
        isConnected -> StudioColors.EmeraldLive
        connectionState is ConnectionState.Connecting ||
            connectionState is ConnectionState.Authenticating -> StudioColors.AmberWarn
        connectionState is ConnectionState.Error -> StudioColors.CrimsonAlert
        else -> StudioColors.TextMuted
    }

    val subtitle = when (connectionState) {
        is ConnectionState.Connected -> {
            val transport = if (connectionState.isUsb) "USB ADB" else "LAN"
            "${connectionState.hostName} (${connectionState.hostOs}) • $transport"
        }
        is ConnectionState.Connecting -> "Connecting to ${connectionState.host}:${connectionState.port}..."
        is ConnectionState.Authenticating -> "Authenticating PIN handshake..."
        is ConnectionState.Error -> "Link offline • check connection"
        ConnectionState.Disconnected -> "Ready • USB ADB or LAN Wi-Fi"
    }

    Column(
        modifier = Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(18.dp))
            .background(StudioColors.SurfaceCard)
            .border(1.dp, StudioColors.BorderHairline, RoundedCornerShape(18.dp))
            .padding(horizontal = 14.dp, vertical = 12.dp),
        verticalArrangement = Arrangement.spacedBy(8.dp)
    ) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.SpaceBetween
        ) {
            Row(
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(10.dp),
                modifier = Modifier.weight(1f)
            ) {
                Box(
                    modifier = Modifier
                        .size(10.dp)
                        .clip(CircleShape)
                        .background(dotColor)
                )
                Column {
                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(6.dp)
                    ) {
                        Text(
                            text = "MIRRORBRIDGE",
                            style = MaterialTheme.typography.titleMedium.copy(
                                fontFamily = FontFamily.Monospace,
                                letterSpacing = 1.2.sp,
                                color = StudioColors.AccentText
                            )
                        )
                        StatusPill(
                            text = if (isConnected) "LIVE" else "STANDBY",
                            fg = if (isConnected) StudioColors.EmeraldLive else StudioColors.TextSecondary,
                            bg = if (isConnected) StudioColors.EmeraldContainer else StudioColors.SurfaceElevated
                        )
                    }
                    Text(
                        text = subtitle,
                        style = MaterialTheme.typography.bodySmall,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis
                    )
                }
            }

            if (isConnected || connectionState is ConnectionState.Connecting ||
                connectionState is ConnectionState.Authenticating
            ) {
                IconButton(
                    onClick = onDisconnect,
                    modifier = Modifier
                        .size(34.dp)
                        .clip(RoundedCornerShape(10.dp))
                        .background(StudioColors.CrimsonContainer)
                ) {
                    Icon(
                        imageVector = Icons.Rounded.LinkOff,
                        contentDescription = "Disconnect",
                        tint = StudioColors.CrimsonAlert,
                        modifier = Modifier.size(18.dp)
                    )
                }
            }
        }

        // Live RTT / FPS / Kbps telemetry row
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .horizontalScroll(rememberScrollState()),
            horizontalArrangement = Arrangement.spacedBy(6.dp)
        ) {
            val rttText = stats.rttMs?.let { "${it} ms" } ?: "-- ms"
            val fpsText = String.format(Locale.US, "%.1f FPS", stats.fps)
            val kbpsText = "${stats.kbps} kbps"
            val resText = if (stats.frameWidth > 0 && stats.frameHeight > 0) {
                "${stats.frameWidth}×${stats.frameHeight}"
            } else {
                "NO VIDEO"
            }

            MetricChip("RTT", rttText, if ((stats.rttMs ?: 999L) <= 25L) StudioColors.EmeraldLive else StudioColors.AccentText)
            MetricChip("RATE", fpsText, StudioColors.AccentText)
            MetricChip("BW", kbpsText, StudioColors.TextPrimary)
            MetricChip("RES", resText, StudioColors.TextSecondary)
        }
    }
}

@Composable
private fun ScreenViewerCard(
    connectionState: ConnectionState,
    videoFrame: VideoFrame?,
    shutterActive: Boolean,
    stats: StreamStats,
    aspectFill: Boolean,
    onToggleAspectFill: () -> Unit,
    onEnterFullscreen: () -> Unit,
    onEnterPip: () -> Unit
) {
    Column(
        modifier = Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(18.dp))
            .background(StudioColors.SurfaceCard)
            .border(
                1.dp,
                if (shutterActive) StudioColors.CrimsonAlert else StudioColors.BorderHairline,
                RoundedCornerShape(18.dp)
            )
    ) {
        Box(
            modifier = Modifier
                .fillMaxWidth()
                .aspectRatio(16f / 9f)
                .background(Color.Black)
        ) {
            PcVideoSurface(
                videoFrame = videoFrame,
                shutterActive = shutterActive,
                connectionState = connectionState,
                aspectFill = aspectFill,
                enableGestures = true,
                compact = false,
                modifier = Modifier.fillMaxSize()
            )
        }

        Row(
            modifier = Modifier
                .fillMaxWidth()
                .background(StudioColors.SurfaceElevated)
                .padding(horizontal = 10.dp, vertical = 6.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.SpaceBetween
        ) {
            Row(
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(6.dp)
            ) {
                Icon(
                    imageVector = Icons.Rounded.Cast,
                    contentDescription = null,
                    tint = if (videoFrame != null && !shutterActive) StudioColors.AccentText else StudioColors.TextMuted,
                    modifier = Modifier.size(16.dp)
                )
                Text(
                    text = when {
                        shutterActive -> "PRIVACY SHUTTER"
                        videoFrame != null -> "Pinch to zoom • ${stats.frameWidth}×${stats.frameHeight}"
                        else -> "PC Screen Preview"
                    },
                    style = MaterialTheme.typography.labelMedium.copy(
                        color = if (shutterActive) StudioColors.CrimsonAlert else StudioColors.TextSecondary
                    )
                )
            }

            Row(horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                CompactActionButton(
                    icon = Icons.Rounded.AspectRatio,
                    label = if (aspectFill) "Fill" else "Fit",
                    onClick = onToggleAspectFill
                )
                CompactActionButton(
                    icon = Icons.Rounded.PictureInPictureAlt,
                    label = "PiP",
                    onClick = onEnterPip
                )
                CompactActionButton(
                    icon = Icons.Rounded.Fullscreen,
                    label = "Full",
                    accent = true,
                    onClick = onEnterFullscreen
                )
            }
        }
    }
}

@Composable
private fun PcVideoSurface(
    videoFrame: VideoFrame?,
    shutterActive: Boolean,
    connectionState: ConnectionState,
    aspectFill: Boolean,
    enableGestures: Boolean,
    compact: Boolean,
    modifier: Modifier = Modifier,
    onSingleTap: (() -> Unit)? = null
) {
    var scale by remember { mutableFloatStateOf(1f) }
    var offset by remember { mutableStateOf(Offset.Zero) }

    val gestureModifier = if (enableGestures) {
        Modifier
            .pointerInput(Unit) {
                detectTapGestures(
                    onTap = { onSingleTap?.invoke() },
                    onDoubleTap = {
                        scale = 1f
                        offset = Offset.Zero
                    }
                )
            }
            .pointerInput(Unit) {
                detectTransformGestures { _, pan, zoom, _ ->
                    val newScale = (scale * zoom).coerceIn(1f, 4f)
                    scale = newScale
                    if (newScale > 1f) {
                        val maxX = (size.width * (newScale - 1f)) / 2f
                        val maxY = (size.height * (newScale - 1f)) / 2f
                        offset = Offset(
                            x = (offset.x + pan.x).coerceIn(-maxX, maxX),
                            y = (offset.y + pan.y).coerceIn(-maxY, maxY)
                        )
                    } else {
                        offset = Offset.Zero
                    }
                }
            }
    } else {
        Modifier
    }

    Box(
        modifier = modifier
            .background(Color.Black)
            .then(gestureModifier),
        contentAlignment = Alignment.Center
    ) {
        when {
            shutterActive -> {
                // Solid privacy shield: zero PC pixels visible when shutter is engaged
                Box(
                    modifier = Modifier
                        .fillMaxSize()
                        .background(
                            Brush.verticalGradient(
                                listOf(Color(0xFF1A090D), Color(0xFF0A0608))
                            )
                        ),
                    contentAlignment = Alignment.Center
                ) {
                    Column(
                        horizontalAlignment = Alignment.CenterHorizontally,
                        verticalArrangement = Arrangement.spacedBy(6.dp),
                        modifier = Modifier.padding(16.dp)
                    ) {
                        Icon(
                            imageVector = Icons.Rounded.VisibilityOff,
                            contentDescription = "Privacy Shutter Active",
                            tint = StudioColors.CrimsonAlert,
                            modifier = Modifier.size(if (compact) 28.dp else 40.dp)
                        )
                        Text(
                            text = "PRIVACY SHUTTER ACTIVE",
                            style = MaterialTheme.typography.titleSmall.copy(
                                fontFamily = FontFamily.Monospace,
                                color = StudioColors.CrimsonAlert
                            ),
                            textAlign = TextAlign.Center
                        )
                        if (!compact) {
                            Text(
                                text = "PC frame cleared & hidden from AI apps.",
                                style = MaterialTheme.typography.bodySmall,
                                textAlign = TextAlign.Center
                            )
                        }
                    }
                }
            }

            videoFrame != null -> {
                val imageBitmap = remember(videoFrame.sequence) {
                    videoFrame.bitmap.asImageBitmap()
                }
                Image(
                    bitmap = imageBitmap,
                    contentDescription = "Live PC Display",
                    contentScale = if (aspectFill) ContentScale.Crop else ContentScale.Fit,
                    modifier = Modifier
                        .fillMaxSize()
                        .graphicsLayer(
                            scaleX = scale,
                            scaleY = scale,
                            translationX = offset.x,
                            translationY = offset.y
                        )
                )
            }

            connectionState is ConnectionState.Connecting ||
                connectionState is ConnectionState.Authenticating -> {
                Column(
                    horizontalAlignment = Alignment.CenterHorizontally,
                    verticalArrangement = Arrangement.spacedBy(10.dp)
                ) {
                    CircularProgressIndicator(
                        color = StudioColors.AccentText,
                        strokeWidth = 2.5.dp,
                        modifier = Modifier.size(28.dp)
                    )
                    if (!compact) {
                        Text(
                            text = if (connectionState is ConnectionState.Authenticating) {
                                "Verifying PIN..."
                            } else {
                                "Opening WebSocket bridge..."
                            },
                            style = MaterialTheme.typography.bodySmall
                        )
                    }
                }
            }

            else -> {
                Column(
                    horizontalAlignment = Alignment.CenterHorizontally,
                    verticalArrangement = Arrangement.spacedBy(6.dp),
                    modifier = Modifier.padding(16.dp)
                ) {
                    Icon(
                        imageVector = Icons.Rounded.Computer,
                        contentDescription = null,
                        tint = StudioColors.TextMuted,
                        modifier = Modifier.size(if (compact) 26.dp else 36.dp)
                    )
                    if (!compact) {
                        Text(
                            text = if (connectionState is ConnectionState.Connected) {
                                "Connected • Waiting for PC video frames"
                            } else {
                                "No PC Stream Active"
                            },
                            style = MaterialTheme.typography.titleSmall,
                            textAlign = TextAlign.Center
                        )
                        Text(
                            text = "Tap USB ADB 1-Tap or pick a LAN desktop below.",
                            style = MaterialTheme.typography.bodySmall,
                            textAlign = TextAlign.Center
                        )
                    }
                }
            }
        }
    }
}

@Composable
private fun FullscreenViewerOverlay(
    connectionState: ConnectionState,
    videoFrame: VideoFrame?,
    shutterActive: Boolean,
    stats: StreamStats,
    audioState: AudioBridgeState,
    aspectFill: Boolean,
    onToggleAspectFill: () -> Unit,
    onExitFullscreen: () -> Unit,
    onEnterPip: () -> Unit,
    onToggleAudioMute: () -> Unit
) {
    var controlsVisible by remember { mutableStateOf(true) }

    Box(
        modifier = Modifier
            .fillMaxSize()
            .background(Color.Black)
    ) {
        PcVideoSurface(
            videoFrame = videoFrame,
            shutterActive = shutterActive,
            connectionState = connectionState,
            aspectFill = aspectFill,
            enableGestures = true,
            compact = false,
            onSingleTap = { controlsVisible = !controlsVisible },
            modifier = Modifier.fillMaxSize()
        )

        // Floating HUD top telemetry pill
        AnimatedVisibility(
            visible = controlsVisible,
            enter = fadeIn(),
            exit = fadeOut(),
            modifier = Modifier
                .align(Alignment.TopCenter)
                .padding(top = 18.dp, start = 16.dp, end = 16.dp)
        ) {
            Row(
                modifier = Modifier
                    .clip(RoundedCornerShape(24.dp))
                    .background(Color(0xCC000000))
                    .border(1.dp, StudioColors.BorderHairline, RoundedCornerShape(24.dp))
                    .padding(horizontal = 14.dp, vertical = 7.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(10.dp)
            ) {
                val hostLabel = (connectionState as? ConnectionState.Connected)?.hostName ?: "MirrorBridge"
                Text(
                    text = hostLabel,
                    style = MaterialTheme.typography.labelMedium.copy(color = StudioColors.AccentText)
                )
                Text(
                    text = "${stats.rttMs ?: "--"}ms • ${String.format(Locale.US, "%.1f", stats.fps)}fps • ${stats.kbps}kbps",
                    style = MaterialTheme.typography.labelSmall.copy(color = StudioColors.TextSecondary)
                )
            }
        }

        // Floating HUD bottom controls
        AnimatedVisibility(
            visible = controlsVisible,
            enter = fadeIn(),
            exit = fadeOut(),
            modifier = Modifier
                .align(Alignment.BottomCenter)
                .padding(bottom = 24.dp)
        ) {
            Row(
                modifier = Modifier
                    .clip(RoundedCornerShape(24.dp))
                    .background(Color(0xD9000000))
                    .border(1.dp, StudioColors.BorderHairline, RoundedCornerShape(24.dp))
                    .padding(horizontal = 10.dp, vertical = 6.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(6.dp)
            ) {
                CompactActionButton(
                    icon = Icons.Rounded.FullscreenExit,
                    label = "Exit",
                    onClick = onExitFullscreen
                )
                CompactActionButton(
                    icon = Icons.Rounded.AspectRatio,
                    label = if (aspectFill) "Fill" else "Fit",
                    onClick = onToggleAspectFill
                )
                CompactActionButton(
                    icon = Icons.Rounded.PictureInPictureAlt,
                    label = "PiP",
                    onClick = onEnterPip
                )
                CompactActionButton(
                    icon = if (audioState.isMuted) Icons.Rounded.MicOff else Icons.Rounded.Mic,
                    label = if (audioState.isMuted) "Muted" else "Audio",
                    accent = audioState.isCapturing && !audioState.isMuted,
                    onClick = onToggleAudioMute
                )
            }
        }
    }
}

@Composable
private fun ConnectionConsoleCard(
    connectionState: ConnectionState,
    discoveredDesktops: List<DiscoveredDesktop>,
    isDiscovering: Boolean,
    hostInput: String,
    portInput: String,
    pinInput: String,
    onHostChange: (String) -> Unit,
    onPortChange: (String) -> Unit,
    onPinChange: (String) -> Unit,
    onConnectUsb: () -> Unit,
    onConnectLan: () -> Unit,
    onSelectDiscovered: (DiscoveredDesktop) -> Unit,
    onRefreshDiscovery: () -> Unit,
    onOpenQrDialog: () -> Unit
) {
    StudioCard(
        title = "PC BRIDGE CONNECTION",
        trailing = {
            TextButton(
                onClick = onOpenQrDialog,
                contentPadding = PaddingValues(horizontal = 8.dp, vertical = 0.dp)
            ) {
                Icon(
                    imageVector = Icons.Rounded.QrCode2,
                    contentDescription = "Paste QR URI",
                    tint = StudioColors.AccentText,
                    modifier = Modifier.size(16.dp)
                )
                Spacer(modifier = Modifier.width(4.dp))
                Text(
                    text = "QR URI",
                    style = MaterialTheme.typography.labelMedium.copy(color = StudioColors.AccentText)
                )
            }
        }
    ) {
        // Error banner
        if (connectionState is ConnectionState.Error) {
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .clip(RoundedCornerShape(10.dp))
                    .background(StudioColors.CrimsonContainer)
                    .border(1.dp, StudioColors.CrimsonAlert.copy(alpha = 0.45f), RoundedCornerShape(10.dp))
                    .padding(horizontal = 10.dp, vertical = 8.dp),
                verticalAlignment = Alignment.CenterVertically
            ) {
                Text(
                    text = connectionState.message,
                    style = MaterialTheme.typography.bodySmall.copy(color = Color(0xFFFECACA))
                )
            }
        }

        // Primary 1-tap USB ADB tunnel button + PIN input row
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            verticalAlignment = Alignment.CenterVertically
        ) {
            Button(
                onClick = onConnectUsb,
                colors = ButtonDefaults.buttonColors(
                    containerColor = StudioColors.Cobalt,
                    contentColor = Color.White
                ),
                shape = RoundedCornerShape(50),
                contentPadding = PaddingValues(horizontal = 14.dp, vertical = 12.dp),
                modifier = Modifier.weight(1.25f)
            ) {
                Icon(
                    imageVector = Icons.Rounded.Usb,
                    contentDescription = null,
                    modifier = Modifier.size(18.dp)
                )
                Spacer(modifier = Modifier.width(6.dp))
                Text(
                    text = "USB ADB 1-Tap",
                    fontWeight = FontWeight.Bold,
                    maxLines = 1
                )
            }

            OutlinedTextField(
                value = pinInput,
                onValueChange = { if (it.length <= 12) onPinChange(it) },
                label = { Text("6-Digit PIN", fontSize = 11.sp) },
                singleLine = true,
                keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number),
                colors = studioTextFieldColors(),
                textStyle = MaterialTheme.typography.bodyMedium.copy(fontFamily = FontFamily.Monospace),
                shape = RoundedCornerShape(10.dp),
                modifier = Modifier.weight(1f)
            )
        }

        // Discovered LAN Desktops (mDNS _mirrorbridge._tcp.)
        Row(
            modifier = Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.SpaceBetween
        ) {
            Row(
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(6.dp)
            ) {
                Icon(
                    imageVector = Icons.Rounded.Wifi,
                    contentDescription = null,
                    tint = StudioColors.AccentText,
                    modifier = Modifier.size(15.dp)
                )
                Text(
                    text = "DISCOVERED LAN DESKTOPS",
                    style = MaterialTheme.typography.labelSmall.copy(color = StudioColors.TextSecondary)
                )
                if (isDiscovering) {
                    CircularProgressIndicator(
                        color = StudioColors.AccentText,
                        strokeWidth = 1.5.dp,
                        modifier = Modifier.size(11.dp)
                    )
                }
            }
            IconButton(
                onClick = onRefreshDiscovery,
                modifier = Modifier.size(28.dp)
            ) {
                Icon(
                    imageVector = Icons.Rounded.Refresh,
                    contentDescription = "Refresh mDNS Discovery",
                    tint = StudioColors.TextSecondary,
                    modifier = Modifier.size(16.dp)
                )
            }
        }

        if (discoveredDesktops.isEmpty()) {
            Text(
                text = "Scanning _mirrorbridge._tcp. on local Wi-Fi...",
                style = MaterialTheme.typography.bodySmall.copy(color = StudioColors.TextMuted)
            )
        } else {
            Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                discoveredDesktops.forEach { desktop ->
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .clip(RoundedCornerShape(10.dp))
                            .background(StudioColors.SurfaceElevated)
                            .border(1.dp, StudioColors.BorderCobalt, RoundedCornerShape(10.dp))
                            .clickable { onSelectDiscovered(desktop) }
                            .padding(horizontal = 12.dp, vertical = 9.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.SpaceBetween
                    ) {
                        Column(modifier = Modifier.weight(1f)) {
                            Text(
                                text = desktop.hostName,
                                style = MaterialTheme.typography.bodyMedium.copy(fontWeight = FontWeight.SemiBold),
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis
                            )
                            Text(
                                text = "${desktop.hostAddress}:${desktop.port} • ${desktop.os}",
                                style = MaterialTheme.typography.labelSmall.copy(color = StudioColors.TextSecondary)
                            )
                        }
                        StatusPill(
                            text = "CONNECT",
                            fg = StudioColors.AccentText,
                            bg = StudioColors.AccentContainer
                        )
                    }
                }
            }
        }

        HorizontalDivider(color = StudioColors.BorderHairline, thickness = 1.dp)

        // Manual Host / Port + Connect LAN
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            verticalAlignment = Alignment.CenterVertically
        ) {
            OutlinedTextField(
                value = hostInput,
                onValueChange = onHostChange,
                label = { Text("LAN Host / IP", fontSize = 11.sp) },
                singleLine = true,
                colors = studioTextFieldColors(),
                textStyle = MaterialTheme.typography.bodyMedium.copy(fontFamily = FontFamily.Monospace),
                shape = RoundedCornerShape(10.dp),
                modifier = Modifier.weight(1.7f)
            )
            OutlinedTextField(
                value = portInput,
                onValueChange = { if (it.length <= 5) onPortChange(it.filter(Char::isDigit)) },
                label = { Text("Port", fontSize = 11.sp) },
                singleLine = true,
                keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number),
                colors = studioTextFieldColors(),
                textStyle = MaterialTheme.typography.bodyMedium.copy(fontFamily = FontFamily.Monospace),
                shape = RoundedCornerShape(10.dp),
                modifier = Modifier.weight(0.8f)
            )
        }

        OutlinedButton(
            onClick = onConnectLan,
            border = BorderStroke(1.dp, StudioColors.AccentText.copy(alpha = 0.7f)),
            colors = ButtonDefaults.outlinedButtonColors(contentColor = StudioColors.AccentText),
            shape = RoundedCornerShape(10.dp),
            modifier = Modifier.fillMaxWidth()
        ) {
            Icon(
                imageVector = Icons.Rounded.Wifi,
                contentDescription = null,
                modifier = Modifier.size(16.dp)
            )
            Spacer(modifier = Modifier.width(6.dp))
            Text("Connect Over LAN Wi-Fi", fontWeight = FontWeight.SemiBold)
        }
    }
}

@Composable
private fun AudioIsolationCard(
    audioState: AudioBridgeState,
    ipcState: IpcServerState,
    targetApp: String,
    onStartAudioBridge: () -> Unit,
    onStopAudioBridge: () -> Unit,
    onToggleMute: () -> Unit,
    onSelectIsolationMode: (AudioIsolationMode) -> Unit,
    onUpdatePcMicPlayback: (Boolean, PcMicAudioRouting) -> Unit,
    onSelectTargetApp: (String) -> Unit
) {
    StudioCard(
        title = "YOUTUBE-ISOLATED AUDIO & ROOT IPC",
        trailing = {
            StatusPill(
                text = when {
                    audioState.isCapturing && audioState.isMuted -> "MUTED"
                    audioState.isCapturing -> "CAPTURING"
                    else -> "IDLE"
                },
                fg = when {
                    audioState.isCapturing && audioState.isMuted -> StudioColors.AmberWarn
                    audioState.isCapturing -> StudioColors.EmeraldLive
                    else -> StudioColors.TextMuted
                },
                bg = when {
                    audioState.isCapturing && audioState.isMuted -> StudioColors.AmberContainer
                    audioState.isCapturing -> StudioColors.EmeraldContainer
                    else -> StudioColors.SurfaceElevated
                }
            )
        }
    ) {
        if (audioState.lastError != null) {
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .clip(RoundedCornerShape(8.dp))
                    .background(StudioColors.CrimsonContainer)
                    .padding(horizontal = 10.dp, vertical = 7.dp)
            ) {
                Text(
                    text = audioState.lastError,
                    style = MaterialTheme.typography.bodySmall.copy(color = Color(0xFFFECACA))
                )
            }
        }

        // Start / Stop Audio Bridge + Mute toggle
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.spacedBy(8.dp)
        ) {
            Button(
                onClick = if (audioState.isCapturing) onStopAudioBridge else onStartAudioBridge,
                colors = ButtonDefaults.buttonColors(
                    containerColor = if (audioState.isCapturing) StudioColors.CrimsonAlert else StudioColors.EmeraldLive,
                    contentColor = if (audioState.isCapturing) Color.White else Color(0xFF041A12)
                ),
                shape = RoundedCornerShape(10.dp),
                contentPadding = PaddingValues(horizontal = 12.dp, vertical = 11.dp),
                modifier = Modifier.weight(1f)
            ) {
                Icon(
                    imageVector = if (audioState.isCapturing) Icons.Rounded.Close else Icons.Rounded.Headphones,
                    contentDescription = null,
                    modifier = Modifier.size(18.dp)
                )
                Spacer(modifier = Modifier.width(6.dp))
                Text(
                    text = if (audioState.isCapturing) "Stop Audio Bridge" else "Start Audio Bridge",
                    fontWeight = FontWeight.Bold
                )
            }

            OutlinedButton(
                onClick = onToggleMute,
                border = BorderStroke(
                    1.dp,
                    if (audioState.isMuted) StudioColors.AmberWarn else StudioColors.BorderHairline
                ),
                colors = ButtonDefaults.outlinedButtonColors(
                    containerColor = if (audioState.isMuted) StudioColors.AmberContainer else StudioColors.SurfaceElevated,
                    contentColor = if (audioState.isMuted) StudioColors.AmberWarn else StudioColors.TextPrimary
                ),
                shape = RoundedCornerShape(10.dp),
                contentPadding = PaddingValues(horizontal = 12.dp, vertical = 11.dp)
            ) {
                Icon(
                    imageVector = if (audioState.isMuted) Icons.AutoMirrored.Rounded.VolumeOff else Icons.AutoMirrored.Rounded.VolumeUp,
                    contentDescription = "Toggle AI Audio Mute",
                    modifier = Modifier.size(18.dp)
                )
                Spacer(modifier = Modifier.width(4.dp))
                Text(if (audioState.isMuted) "Muted" else "Mute")
            }
        }

        // Isolation Mode Segmented Selector
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.spacedBy(8.dp)
        ) {
            AudioIsolationMode.entries.forEach { mode ->
                val selected = audioState.isolationMode == mode
                Box(
                    modifier = Modifier
                        .weight(1f)
                        .clip(RoundedCornerShape(10.dp))
                        .background(if (selected) StudioColors.AccentContainer else StudioColors.SurfaceElevated)
                        .border(
                            1.dp,
                            if (selected) StudioColors.AccentText else StudioColors.BorderHairline,
                            RoundedCornerShape(10.dp)
                        )
                        .clickable { onSelectIsolationMode(mode) }
                        .padding(horizontal = 10.dp, vertical = 9.dp),
                    contentAlignment = Alignment.Center
                ) {
                    Text(
                        text = mode.shortLabel,
                        style = MaterialTheme.typography.labelMedium.copy(
                            color = if (selected) StudioColors.AccentText else StudioColors.TextSecondary,
                            fontWeight = FontWeight.SemiBold
                        ),
                        textAlign = TextAlign.Center
                    )
                }
            }
        }

        // Excluded apps explanation
        val modeDetail = when (audioState.isolationMode) {
            AudioIsolationMode.EXCLUDE_YOUTUBE_MEDIA -> {
                val names = audioState.excludedApps.joinToString(", ") { it.displayName }
                if (names.isNotEmpty()) {
                    "Excluding ${audioState.excludedApps.size} media UIDs ($names) + self UID while capturing AI voice & media."
                } else {
                    "Captures Voice Comm + Assistant + Media while excluding installed YouTube/Spotify/Netflix/Twitch/TikTok UIDs."
                }
            }

            AudioIsolationMode.VOICE_ASSISTANT_ONLY ->
                "Strict mode: captures ONLY USAGE_VOICE_COMMUNICATION & USAGE_ASSISTANT (all media apps ignored)."
        }
        Text(
            text = modeDetail,
            style = MaterialTheme.typography.bodySmall
        )

        // Live Audio VU Meters
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.spacedBy(10.dp)
        ) {
            AudioMeterBar(
                label = "AI -> PC (0x03)",
                level = audioState.captureLevel,
                accent = StudioColors.AccentText,
                modifier = Modifier.weight(1f)
            )
            AudioMeterBar(
                label = "PC MIC -> PHONE (0x02)",
                level = audioState.pcMicLevel,
                accent = StudioColors.EmeraldLive,
                modifier = Modifier.weight(1f)
            )
        }

        // PC Mic Local AudioTrack Playback & Routing Toggle
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .clip(RoundedCornerShape(10.dp))
                .background(StudioColors.SurfaceElevated)
                .padding(horizontal = 12.dp, vertical = 8.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.SpaceBetween
        ) {
            Column(modifier = Modifier.weight(1f)) {
                Text(
                    text = "Local PC Mic Playback",
                    style = MaterialTheme.typography.bodyMedium.copy(fontWeight = FontWeight.Medium)
                )
                Text(
                    text = "Route: ${audioState.pcMicRouting.label} (always sent to IPC :${ipcState.port})",
                    style = MaterialTheme.typography.bodySmall
                )
            }
            Row(
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(8.dp)
            ) {
                TextButton(
                    onClick = {
                        val next = if (audioState.pcMicRouting == PcMicAudioRouting.VOICE_COMMUNICATION) {
                            PcMicAudioRouting.MEDIA_SPEAKER
                        } else {
                            PcMicAudioRouting.VOICE_COMMUNICATION
                        }
                        onUpdatePcMicPlayback(audioState.pcMicPlaybackEnabled, next)
                    },
                    contentPadding = PaddingValues(horizontal = 8.dp, vertical = 0.dp)
                ) {
                    Text(
                        text = if (audioState.pcMicRouting == PcMicAudioRouting.VOICE_COMMUNICATION) "COMM" else "MEDIA",
                        style = MaterialTheme.typography.labelMedium.copy(color = StudioColors.AccentText)
                    )
                }
                Switch(
                    checked = audioState.pcMicPlaybackEnabled,
                    onCheckedChange = { enabled ->
                        onUpdatePcMicPlayback(enabled, audioState.pcMicRouting)
                    },
                    colors = SwitchDefaults.colors(
                        checkedThumbColor = StudioColors.ObsidianBg,
                        checkedTrackColor = StudioColors.AccentText
                    )
                )
            }
        }

        // Target AI App Selector
        Row(
            modifier = Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.SpaceBetween
        ) {
            Text(
                text = "TARGET AI",
                style = MaterialTheme.typography.labelSmall.copy(color = StudioColors.TextSecondary)
            )
            Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                listOf("gemini" to "Gemini", "chatgpt" to "ChatGPT", "claude" to "Claude").forEach { (id, label) ->
                    val selected = targetApp == id
                    Box(
                        modifier = Modifier
                            .clip(RoundedCornerShape(8.dp))
                            .background(if (selected) StudioColors.AccentContainer else StudioColors.SurfaceElevated)
                            .border(
                                1.dp,
                                if (selected) StudioColors.AccentText else StudioColors.BorderHairline,
                                RoundedCornerShape(8.dp)
                            )
                            .clickable { onSelectTargetApp(id) }
                            .padding(horizontal = 10.dp, vertical = 5.dp)
                    ) {
                        Text(
                            text = label,
                            style = MaterialTheme.typography.labelMedium.copy(
                                color = if (selected) StudioColors.AccentText else StudioColors.TextSecondary
                            )
                        )
                    }
                }
            }
        }

        HorizontalDivider(color = StudioColors.BorderHairline, thickness = 1.dp)

        // LSPosed Root Hook Live Status Pills (127.0.0.1:7879)
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .horizontalScroll(rememberScrollState()),
            horizontalArrangement = Arrangement.spacedBy(6.dp),
            verticalAlignment = Alignment.CenterVertically
        ) {
            Icon(
                imageVector = Icons.Rounded.Security,
                contentDescription = null,
                tint = if (ipcState.isLsposedConnected) StudioColors.EmeraldLive else StudioColors.TextMuted,
                modifier = Modifier.size(15.dp)
            )
            StatusPill(
                text = if (ipcState.isRunning) "IPC :${ipcState.port}" else "IPC OFF",
                fg = if (ipcState.isRunning) StudioColors.AccentText else StudioColors.TextMuted,
                bg = StudioColors.SurfaceElevated
            )
            StatusPill(
                text = if (ipcState.isLsposedConnected) "LSPosed (${ipcState.connectedClients})" else "LSPosed Standby",
                fg = if (ipcState.isLsposedConnected) StudioColors.EmeraldLive else StudioColors.TextMuted,
                bg = if (ipcState.isLsposedConnected) StudioColors.EmeraldContainer else StudioColors.SurfaceElevated
            )
            StatusPill(
                text = "CAM2",
                fg = if (ipcState.hookStatus.camera2Active) StudioColors.EmeraldLive else StudioColors.TextMuted,
                bg = if (ipcState.hookStatus.camera2Active) StudioColors.EmeraldContainer else StudioColors.SurfaceElevated
            )
            StatusPill(
                text = "MIC HOOK",
                fg = if (ipcState.hookStatus.audioRecordActive) StudioColors.EmeraldLive else StudioColors.TextMuted,
                bg = if (ipcState.hookStatus.audioRecordActive) StudioColors.EmeraldContainer else StudioColors.SurfaceElevated
            )
            StatusPill(
                text = "AI HOOK",
                fg = if (ipcState.hookStatus.audioTrackActive) StudioColors.EmeraldLive else StudioColors.TextMuted,
                bg = if (ipcState.hookStatus.audioTrackActive) StudioColors.EmeraldContainer else StudioColors.SurfaceElevated
            )
        }
    }
}

@Composable
private fun PairingGuideCard(
    expanded: Boolean,
    onToggleExpanded: () -> Unit
) {
    val clipboard = LocalClipboardManager.current
    val adbCmd = "adb reverse tcp:7878 tcp:7878"

    Column(
        modifier = Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(18.dp))
            .background(StudioColors.SurfaceCard)
            .border(1.dp, StudioColors.BorderHairline, RoundedCornerShape(18.dp))
    ) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .clickable(onClick = onToggleExpanded)
                .padding(horizontal = 14.dp, vertical = 12.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.SpaceBetween
        ) {
            Row(
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(8.dp)
            ) {
                Icon(
                    imageVector = Icons.AutoMirrored.Rounded.HelpOutline,
                    contentDescription = null,
                    tint = StudioColors.AccentText,
                    modifier = Modifier.size(18.dp)
                )
                Text(
                    text = "How to pair with Gemini Live / ChatGPT",
                    style = MaterialTheme.typography.titleMedium
                )
            }
            Icon(
                imageVector = if (expanded) Icons.Rounded.ExpandLess else Icons.Rounded.ExpandMore,
                contentDescription = if (expanded) "Collapse Guide" else "Expand Guide",
                tint = StudioColors.TextSecondary
            )
        }

        AnimatedVisibility(visible = expanded) {
            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(start = 14.dp, end = 14.dp, bottom = 14.dp),
                verticalArrangement = Arrangement.spacedBy(10.dp)
            ) {
                HorizontalDivider(color = StudioColors.BorderHairline, thickness = 1.dp)

                GuideStep(
                    number = "1",
                    title = "Android 14+ Single-App Screen Share (Zero Root)",
                    body = "Tap 'Full' on the PC viewer above, switch to Gemini Live or ChatGPT, tap Share Screen -> 'Share a single app' -> select MirrorBridge. Your AI sees ONLY your PC monitor while you multitask freely."
                )

                GuideStep(
                    number = "2",
                    title = "Watch YouTube While Streaming AI Voice to PC Headset",
                    body = "Tap 'Start Audio Bridge' with 'YT Excluded' active. MirrorBridge excludes YouTube, YT Music, Spotify, Netflix, Twitch, and TikTok UIDs so only Gemini/ChatGPT audio streams to your PC."
                )

                GuideStep(
                    number = "3",
                    title = "USB Tunnel & ADB Virtual Display / PiP",
                    body = "Connect USB with Debugging enabled and run the command below for sub-15 ms latency. Use the PiP button or an ADB secondary display (overlay_display_devices) to keep the PC stream alive off-screen."
                )

                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .clip(RoundedCornerShape(8.dp))
                        .background(StudioColors.SurfaceInput)
                        .border(1.dp, StudioColors.BorderHairline, RoundedCornerShape(8.dp))
                        .padding(horizontal = 10.dp, vertical = 8.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.SpaceBetween
                ) {
                    Text(
                        text = adbCmd,
                        style = MaterialTheme.typography.labelMedium.copy(color = StudioColors.AccentText),
                        modifier = Modifier.weight(1f)
                    )
                    IconButton(
                        onClick = { clipboard.setText(AnnotatedString(adbCmd)) },
                        modifier = Modifier.size(28.dp)
                    ) {
                        Icon(
                            imageVector = Icons.Rounded.ContentCopy,
                            contentDescription = "Copy ADB command",
                            tint = StudioColors.TextSecondary,
                            modifier = Modifier.size(15.dp)
                        )
                    }
                }
            }
        }
    }
}

@Composable
private fun GuideStep(number: String, title: String, body: String) {
    Row(
        horizontalArrangement = Arrangement.spacedBy(10.dp),
        verticalAlignment = Alignment.Top
    ) {
        Box(
            modifier = Modifier
                .size(22.dp)
                .clip(CircleShape)
                .background(StudioColors.AccentContainer)
                .border(1.dp, StudioColors.AccentText.copy(alpha = 0.6f), CircleShape),
            contentAlignment = Alignment.Center
        ) {
            Text(
                text = number,
                style = MaterialTheme.typography.labelSmall.copy(color = StudioColors.AccentText)
            )
        }
        Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
            Text(
                text = title,
                style = MaterialTheme.typography.bodyMedium.copy(fontWeight = FontWeight.SemiBold)
            )
            Text(
                text = body,
                style = MaterialTheme.typography.bodySmall
            )
        }
    }
}

@Composable
private fun QrUriImportDialog(
    onDismiss: () -> Unit,
    onParsed: (ParsedQrEndpoint) -> Unit
) {
    val clipboard = LocalClipboardManager.current
    var uriText by remember {
        mutableStateOf(clipboard.getText()?.text?.trim().orEmpty())
    }
    var parseError by remember { mutableStateOf<String?>(null) }
    var showScanner by remember { mutableStateOf(false) }

    if (showScanner) {
        QrScannerDialog(
            onDismiss = { showScanner = false },
            onScanned = { scanned ->
                showScanner = false
                uriText = scanned
                val parsed = MirrorProtocol.parseQrUri(scanned)
                if (parsed != null) {
                    onParsed(parsed)
                } else {
                    parseError = "Invalid MirrorBridge QR URI format."
                }
            }
        )
    }

    AlertDialog(
        onDismissRequest = onDismiss,
        containerColor = StudioColors.SurfaceCard,
        title = {
            Text(
                text = "Import QR Pairing URI",
                style = MaterialTheme.typography.titleMedium
            )
        },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Text(
                    text = "Paste a mirrorbridge://connect?... or http://ip:port/?pin=... URI scanned from MirrorBridge Desktop.",
                    style = MaterialTheme.typography.bodySmall
                )
                OutlinedTextField(
                    value = uriText,
                    onValueChange = {
                        uriText = it
                        parseError = null
                    },
                    placeholder = {
                        Text(
                            text = "mirrorbridge://connect?host=192.168.1.42&port=7878&pin=482910",
                            fontSize = 11.sp
                        )
                    },
                    colors = studioTextFieldColors(),
                    textStyle = MaterialTheme.typography.bodySmall.copy(fontFamily = FontFamily.Monospace),
                    shape = RoundedCornerShape(10.dp),
                    modifier = Modifier.fillMaxWidth()
                )
                OutlinedButton(
                    onClick = { showScanner = true },
                    border = BorderStroke(1.dp, StudioColors.AccentText.copy(alpha = 0.7f)),
                    colors = ButtonDefaults.outlinedButtonColors(
                        containerColor = StudioColors.AccentContainer,
                        contentColor = StudioColors.AccentText
                    ),
                    modifier = Modifier.fillMaxWidth(),
                    shape = RoundedCornerShape(10.dp)
                ) {
                    Icon(
                        imageVector = Icons.Rounded.QrCode2,
                        contentDescription = null,
                        tint = StudioColors.AccentText,
                        modifier = Modifier.size(18.dp)
                    )
                    Spacer(modifier = Modifier.width(8.dp))
                    Text(
                        "Scan QR with camera",
                        fontWeight = FontWeight.SemiBold,
                        color = StudioColors.AccentText
                    )
                }

                if (parseError != null) {
                    Text(
                        text = parseError!!,
                        style = MaterialTheme.typography.bodySmall.copy(color = StudioColors.CrimsonAlert)
                    )
                }
            }
        },
        confirmButton = {
            Button(
                onClick = {
                    val parsed = MirrorProtocol.parseQrUri(uriText)
                    if (parsed != null) {
                        onParsed(parsed)
                    } else {
                        parseError = "Invalid MirrorBridge QR URI format."
                    }
                },
                colors = ButtonDefaults.buttonColors(
                    containerColor = StudioColors.Cobalt,
                    contentColor = Color.White
                )
            ) {
                Text("Parse & Connect", fontWeight = FontWeight.Bold)
            }
        },
        dismissButton = {
            TextButton(onClick = onDismiss) {
                Text("Cancel", color = StudioColors.TextSecondary)
            }
        }
    )
}

@Composable
private fun StudioCard(
    title: String,
    trailing: (@Composable () -> Unit)? = null,
    content: @Composable () -> Unit
) {
    Column(
        modifier = Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(18.dp))
            .background(StudioColors.SurfaceCard)
            .border(1.dp, StudioColors.BorderHairline, RoundedCornerShape(18.dp))
            .padding(14.dp),
        verticalArrangement = Arrangement.spacedBy(10.dp)
    ) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.SpaceBetween
        ) {
            Text(
                text = title,
                style = MaterialTheme.typography.labelMedium.copy(
                    color = StudioColors.TextSecondary,
                    letterSpacing = 0.8.sp
                )
            )
            trailing?.invoke()
        }
        content()
    }
}

@Composable
private fun MetricChip(label: String, value: String, valueColor: Color) {
    Row(
        modifier = Modifier
            .clip(RoundedCornerShape(8.dp))
            .background(StudioColors.SurfaceInput)
            .border(1.dp, StudioColors.BorderHairline, RoundedCornerShape(8.dp))
            .padding(horizontal = 8.dp, vertical = 4.dp),
        horizontalArrangement = Arrangement.spacedBy(5.dp),
        verticalAlignment = Alignment.CenterVertically
    ) {
        Text(
            text = label,
            style = MaterialTheme.typography.labelSmall.copy(color = StudioColors.TextMuted)
        )
        Text(
            text = value,
            style = MaterialTheme.typography.labelMedium.copy(color = valueColor)
        )
    }
}

@Composable
private fun StatusPill(text: String, fg: Color, bg: Color) {
    Box(
        modifier = Modifier
            .clip(RoundedCornerShape(6.dp))
            .background(bg)
            .padding(horizontal = 7.dp, vertical = 3.dp)
    ) {
        Text(
            text = text,
            style = MaterialTheme.typography.labelSmall.copy(color = fg, fontWeight = FontWeight.SemiBold)
        )
    }
}

@Composable
private fun CompactActionButton(
    icon: ImageVector,
    label: String,
    accent: Boolean = false,
    onClick: () -> Unit
) {
    Row(
        modifier = Modifier
            .clip(RoundedCornerShape(8.dp))
            .background(if (accent) StudioColors.AccentContainer else StudioColors.SurfaceCard)
            .border(
                1.dp,
                if (accent) StudioColors.AccentText.copy(alpha = 0.7f) else StudioColors.BorderHairline,
                RoundedCornerShape(8.dp)
            )
            .clickable(onClick = onClick)
            .padding(horizontal = 9.dp, vertical = 5.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(4.dp)
    ) {
        Icon(
            imageVector = icon,
            contentDescription = label,
            tint = if (accent) StudioColors.AccentText else StudioColors.TextPrimary,
            modifier = Modifier.size(15.dp)
        )
        Text(
            text = label,
            style = MaterialTheme.typography.labelSmall.copy(
                color = if (accent) StudioColors.AccentText else StudioColors.TextPrimary
            )
        )
    }
}

@Composable
private fun AudioMeterBar(
    label: String,
    level: Float,
    accent: Color,
    modifier: Modifier = Modifier
) {
    Column(
        modifier = modifier,
        verticalArrangement = Arrangement.spacedBy(4.dp)
    ) {
        Row(
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(4.dp)
        ) {
            Icon(
                imageVector = Icons.Rounded.GraphicEq,
                contentDescription = null,
                tint = accent,
                modifier = Modifier.size(12.dp)
            )
            Text(
                text = label,
                style = MaterialTheme.typography.labelSmall.copy(color = StudioColors.TextSecondary),
                maxLines = 1,
                overflow = TextOverflow.Ellipsis
            )
        }
        LinearProgressIndicator(
            progress = { level.coerceIn(0f, 1f) },
            color = accent,
            trackColor = StudioColors.SurfaceInput,
            modifier = Modifier
                .fillMaxWidth()
                .height(5.dp)
                .clip(RoundedCornerShape(3.dp))
        )
    }
}

@Composable
private fun LiveCaptionRelayCard(
    relayState: LiveCaptionRelayState,
    enabledInSettings: Boolean,
    onOpenAccessibilitySettings: () -> Unit
) {
    val active = relayState.serviceConnected || enabledInSettings
    Surface(
        shape = RoundedCornerShape(18.dp),
        color = StudioColors.SurfaceCard,
        border = BorderStroke(
            1.dp,
            if (active) StudioColors.AccentText.copy(alpha = 0.45f) else StudioColors.BorderHairline
        ),
        modifier = Modifier.fillMaxWidth()
    ) {
        Column(
            modifier = Modifier.padding(14.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp)
        ) {
            Row(
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.SpaceBetween,
                modifier = Modifier.fillMaxWidth()
            ) {
                Text(
                    text = "LIVE AI TEXT → PC OVERLAY",
                    style = MaterialTheme.typography.labelMedium.copy(
                        color = StudioColors.AccentText,
                        fontWeight = FontWeight.Bold,
                        letterSpacing = 0.8.sp
                    )
                )
                Text(
                    text = if (active) "ZERO-STT ACTIVE (${relayState.sentCount})" else "OFF",
                    style = MaterialTheme.typography.labelSmall.copy(
                        color = if (active) StudioColors.EmeraldLive else StudioColors.TextMuted,
                        fontFamily = FontFamily.Monospace,
                        fontWeight = FontWeight.SemiBold
                    )
                )
            }

            Text(
                text = "Reads exact live captions directly from Gemini Live, ChatGPT, or Android Live Caption (no speech-to-text) and mirrors them onto your minimal PC overlay.",
                style = MaterialTheme.typography.bodySmall.copy(
                    color = StudioColors.TextSecondary,
                    lineHeight = 17.sp
                )
            )

            if (relayState.lastCaption.isNotBlank()) {
                Text(
                    text = "“${relayState.lastCaption}”",
                    style = MaterialTheme.typography.bodySmall.copy(
                        color = StudioColors.TextPrimary,
                        fontFamily = FontFamily.SansSerif
                    ),
                    maxLines = 2,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier
                        .fillMaxWidth()
                        .clip(RoundedCornerShape(8.dp))
                        .background(StudioColors.SurfaceInput)
                        .padding(horizontal = 10.dp, vertical = 8.dp)
                )
            }

            OutlinedButton(
                onClick = onOpenAccessibilitySettings,
                border = BorderStroke(
                    1.dp,
                    if (active) StudioColors.EmeraldLive.copy(alpha = 0.5f) else StudioColors.AccentText
                ),
                shape = RoundedCornerShape(10.dp),
                modifier = Modifier.fillMaxWidth()
            ) {
                Text(
                    text = if (active) {
                        "Live Text Sync Enabled — Open Accessibility Settings"
                    } else {
                        "Enable Live AI Text Sync (Accessibility)"
                    },
                    style = MaterialTheme.typography.labelMedium.copy(
                        color = if (active) StudioColors.EmeraldLive else StudioColors.AccentText,
                        fontWeight = FontWeight.SemiBold
                    )
                )
            }
        }
    }
}

@Composable
private fun studioTextFieldColors() = OutlinedTextFieldDefaults.colors(
    focusedBorderColor = StudioColors.AccentText,
    unfocusedBorderColor = StudioColors.BorderHairline,
    focusedContainerColor = StudioColors.SurfaceInput,
    unfocusedContainerColor = StudioColors.SurfaceInput,
    focusedLabelColor = StudioColors.AccentText,
    unfocusedLabelColor = StudioColors.TextSecondary,
    focusedTextColor = StudioColors.TextPrimary,
    unfocusedTextColor = StudioColors.TextPrimary,
    cursorColor = StudioColors.AccentText
)
