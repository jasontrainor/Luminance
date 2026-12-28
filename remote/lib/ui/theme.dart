import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

/// Palette: Luminance brand — near-black background, orange → yellow accent.
abstract final class Palette {
  static const bg = Color(0xFF080B12);
  static const surface = Color(0xFF12151D);
  static const surfaceHigh = Color(0xFF1A1E29);
  static const surfaceHighest = Color(0xFF232838);
  static const outline = Color(0xFF2C3244);
  static const accent = Color(0xFFFF9900);
  static const accentDeep = Color(0xFFFF5500);
  static const accent2 = Color(0xFFFFE000);
  static const textDim = Color(0xFF9AA2B8);
  static const textFaint = Color(0xFF6C7383);

  /// Watched progress, as on the TV.
  static const progress = LinearGradient(
    colors: [accentDeep, accent, Color(0xFFFFB800)],
    stops: [0, 0.6, 1],
  );
  static const good = Color(0xFF5BD69A);
  static const warn = Color(0xFFFFC266);
  static const bad = Color(0xFFFF7A85);

  static const accentGradient = LinearGradient(
    begin: Alignment.topLeft,
    end: Alignment.bottomRight,
    colors: [accentDeep, accent, accent2],
  );
}

ThemeData buildTheme() {
  final scheme =
      ColorScheme.fromSeed(
        seedColor: Palette.accent,
        brightness: Brightness.dark,
      ).copyWith(
        primary: Palette.accent,
        secondary: Palette.accent2,
        surface: Palette.bg,
        surfaceContainerLowest: Palette.bg,
        surfaceContainerLow: Palette.surface,
        surfaceContainer: Palette.surface,
        surfaceContainerHigh: Palette.surfaceHigh,
        surfaceContainerHighest: Palette.surfaceHighest,
        outline: Palette.outline,
        outlineVariant: Palette.outline,
        onSurfaceVariant: Palette.textDim,
        error: Palette.bad,
      );
  final base = ThemeData(
    colorScheme: scheme,
    useMaterial3: true,
    brightness: Brightness.dark,
    scaffoldBackgroundColor: Palette.bg,
    splashFactory: InkSparkle.splashFactory,
  );
  return base.copyWith(
    textTheme: base.textTheme.apply(
      bodyColor: Colors.white,
      displayColor: Colors.white,
    ),
    appBarTheme: const AppBarTheme(
      backgroundColor: Colors.transparent,
      surfaceTintColor: Colors.transparent,
      elevation: 0,
      centerTitle: false,
      systemOverlayStyle: SystemUiOverlayStyle(
        statusBarColor: Colors.transparent,
        statusBarIconBrightness: Brightness.light,
        systemNavigationBarColor: Palette.bg,
      ),
    ),
    navigationBarTheme: NavigationBarThemeData(
      backgroundColor: Palette.surface,
      indicatorColor: Palette.accent.withValues(alpha: 0.18),
      height: 68,
      labelBehavior: NavigationDestinationLabelBehavior.alwaysShow,
      iconTheme: WidgetStateProperty.resolveWith(
        (s) => IconThemeData(
          color: s.contains(WidgetState.selected)
              ? Palette.accent
              : Palette.textDim,
        ),
      ),
    ),
    bottomSheetTheme: const BottomSheetThemeData(
      backgroundColor: Palette.surface,
      surfaceTintColor: Colors.transparent,
      showDragHandle: true,
      shape: RoundedRectangleBorder(
        borderRadius: BorderRadius.vertical(top: Radius.circular(28)),
      ),
    ),
    snackBarTheme: SnackBarThemeData(
      behavior: SnackBarBehavior.floating,
      backgroundColor: Palette.surfaceHighest,
      contentTextStyle: const TextStyle(color: Colors.white),
      shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(14)),
    ),
    sliderTheme: const SliderThemeData(
      trackHeight: 5,
      activeTrackColor: Palette.accent,
      inactiveTrackColor: Palette.surfaceHighest,
      thumbColor: Colors.white,
      overlayShape: RoundSliderOverlayShape(overlayRadius: 22),
    ),
    inputDecorationTheme: InputDecorationTheme(
      filled: true,
      fillColor: Palette.surfaceHigh,
      border: OutlineInputBorder(
        borderRadius: BorderRadius.circular(16),
        borderSide: BorderSide.none,
      ),
      contentPadding: const EdgeInsets.symmetric(horizontal: 18, vertical: 16),
    ),
    pageTransitionsTheme: const PageTransitionsTheme(
      builders: {TargetPlatform.android: FadeForwardsPageTransitionsBuilder()},
    ),
  );
}
