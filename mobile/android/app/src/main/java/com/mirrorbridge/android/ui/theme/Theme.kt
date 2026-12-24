package com.mirrorbridge.android.ui.theme

import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Typography
import androidx.compose.material3.darkColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.sp

object StudioColors {
    val ObsidianBg = Color(0xFF080B10)
    val SurfaceCard = Color(0xFF101620)
    val SurfaceElevated = Color(0xFF161F2D)
    val SurfaceInput = Color(0xFF0C121B)
    val BorderHairline = Color(0xFF233044)
    val BorderCyan = Color(0xFF164E63)

    val CyanPrimary = Color(0xFF22D3EE)
    val CyanBright = Color(0xFF00E5FF)
    val CyanContainer = Color(0xFF0B2A36)

    val EmeraldLive = Color(0xFF10B981)
    val EmeraldContainer = Color(0xFF072A20)

    val AmberWarn = Color(0xFFF59E0B)
    val AmberContainer = Color(0xFF2D2108)

    val CrimsonAlert = Color(0xFFEF4444)
    val CrimsonContainer = Color(0xFF2E1115)

    val TextPrimary = Color(0xFFF1F5F9)
    val TextSecondary = Color(0xFF94A3B8)
    val TextMuted = Color(0xFF64748B)
}

private val MirrorBridgeDarkScheme = darkColorScheme(
    primary = StudioColors.CyanPrimary,
    onPrimary = Color(0xFF041318),
    primaryContainer = StudioColors.CyanContainer,
    onPrimaryContainer = StudioColors.CyanBright,
    secondary = StudioColors.EmeraldLive,
    onSecondary = Color(0xFF041A12),
    secondaryContainer = StudioColors.EmeraldContainer,
    onSecondaryContainer = StudioColors.EmeraldLive,
    tertiary = StudioColors.AmberWarn,
    error = StudioColors.CrimsonAlert,
    onError = Color.White,
    errorContainer = StudioColors.CrimsonContainer,
    onErrorContainer = Color(0xFFFECACA),
    background = StudioColors.ObsidianBg,
    onBackground = StudioColors.TextPrimary,
    surface = StudioColors.SurfaceCard,
    onSurface = StudioColors.TextPrimary,
    surfaceVariant = StudioColors.SurfaceElevated,
    onSurfaceVariant = StudioColors.TextSecondary,
    outline = StudioColors.BorderHairline
)

private val StudioTypography = Typography(
    titleLarge = TextStyle(
        fontWeight = FontWeight.Bold,
        fontSize = 20.sp,
        letterSpacing = (-0.3).sp,
        color = StudioColors.TextPrimary
    ),
    titleMedium = TextStyle(
        fontWeight = FontWeight.SemiBold,
        fontSize = 15.sp,
        letterSpacing = 0.sp,
        color = StudioColors.TextPrimary
    ),
    titleSmall = TextStyle(
        fontWeight = FontWeight.SemiBold,
        fontSize = 13.sp,
        letterSpacing = 0.2.sp,
        color = StudioColors.TextSecondary
    ),
    bodyMedium = TextStyle(
        fontWeight = FontWeight.Normal,
        fontSize = 13.sp,
        lineHeight = 18.sp,
        color = StudioColors.TextPrimary
    ),
    bodySmall = TextStyle(
        fontWeight = FontWeight.Normal,
        fontSize = 12.sp,
        lineHeight = 16.sp,
        color = StudioColors.TextSecondary
    ),
    labelMedium = TextStyle(
        fontFamily = FontFamily.Monospace,
        fontWeight = FontWeight.Medium,
        fontSize = 11.sp,
        letterSpacing = 0.3.sp
    ),
    labelSmall = TextStyle(
        fontFamily = FontFamily.Monospace,
        fontWeight = FontWeight.Medium,
        fontSize = 10.sp,
        letterSpacing = 0.4.sp
    )
)

@Composable
fun MirrorBridgeTheme(content: @Composable () -> Unit) {
    MaterialTheme(
        colorScheme = MirrorBridgeDarkScheme,
        typography = StudioTypography,
        content = content
    )
}
