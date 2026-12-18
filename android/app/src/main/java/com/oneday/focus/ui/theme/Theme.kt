package com.oneday.focus.ui.theme

import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Typography
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.sp

object OneDayColors {
    // Wheat White 3-Tier Surface Hierarchy (matches desktop index.css)
    val Wheat50 = Color(0xFFFCFBF9)
    val Wheat100 = Color(0xFFF6F3EE)
    val Wheat200 = Color(0xFFF3EFE8)
    val Wheat300 = Color(0xFFECE6DC)
    val Wheat400 = Color(0xFFD5CEC2)

    val BorderSubtle = Color(0xFFE6E0D6)
    val BorderStrong = Color(0xFFD5CEC2)
    val BorderFocus = Color(0xFF8E7F6B)

    val TextPrimary = Color(0xFF221E19)
    val TextSecondary = Color(0xFF655D4F)
    val TextMuted = Color(0xFF8C8375)

    // Category / Classification Accents
    val CatBuilding = Color(0xFF15803D)
    val CatBuildingBg = Color(0xFFECFDF3)
    val CatBuildingBorder = Color(0xFFBBF7D0)

    val CatLearning = Color(0xFF1D4ED8)
    val CatLearningBg = Color(0xFFEFF6FF)
    val CatLearningBorder = Color(0xFFBFDBFE)

    val CatGaming = Color(0xFF7E22CE)
    val CatGamingBg = Color(0xFFFAF5FF)

    val CatChilling = Color(0xFFC2410C)
    val CatChillingBg = Color(0xFFFFF7ED)
    val CatChillingBorder = Color(0xFFFED7AA)

    val CatNeutral = Color(0xFF78716C)
}

private val OneDayLightScheme = lightColorScheme(
    primary = OneDayColors.CatBuilding,
    onPrimary = Color.White,
    primaryContainer = OneDayColors.CatBuildingBg,
    onPrimaryContainer = OneDayColors.CatBuilding,
    secondary = OneDayColors.CatLearning,
    onSecondary = Color.White,
    secondaryContainer = OneDayColors.CatLearningBg,
    onSecondaryContainer = OneDayColors.CatLearning,
    background = OneDayColors.Wheat100,
    onBackground = OneDayColors.TextPrimary,
    surface = OneDayColors.Wheat50,
    onSurface = OneDayColors.TextPrimary,
    surfaceVariant = OneDayColors.Wheat200,
    onSurfaceVariant = OneDayColors.TextSecondary,
    outline = OneDayColors.BorderSubtle,
    outlineVariant = OneDayColors.BorderStrong,
)

private val OneDayTypography = Typography(
    titleLarge = TextStyle(
        fontSize = 20.sp,
        fontWeight = FontWeight.SemiBold,
        color = OneDayColors.TextPrimary,
        letterSpacing = (-0.3).sp
    ),
    titleMedium = TextStyle(
        fontSize = 15.sp,
        fontWeight = FontWeight.SemiBold,
        color = OneDayColors.TextPrimary
    ),
    bodyMedium = TextStyle(
        fontSize = 13.sp,
        fontWeight = FontWeight.Normal,
        color = OneDayColors.TextPrimary
    ),
    labelSmall = TextStyle(
        fontSize = 11.sp,
        fontWeight = FontWeight.Medium,
        color = OneDayColors.TextMuted
    )
)

@Composable
fun OneDayTheme(content: @Composable () -> Unit) {
    MaterialTheme(
        colorScheme = OneDayLightScheme,
        typography = OneDayTypography,
        content = content
    )
}
