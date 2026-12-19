import 'dart:async';

import 'package:cached_network_image/cached_network_image.dart';
import 'package:material_ui/material_ui.dart';

import '../connection/remote_client.dart';
import '../protocol/messages.dart';
import 'app_scope.dart';
import 'theme.dart';

/// Artwork from the desktop's /image endpoint, requested at display size,
/// cached on disk and in memory (keyed without the token).
class ArtImage extends StatelessWidget {
  const ArtImage({
    super.key,
    required this.itemId,
    this.imageType = 'Primary',
    this.fallbackType,
    this.width = 200,
    this.radius = 14,
    this.label,
    this.fit = BoxFit.cover,
  });

  final String itemId;
  final String imageType;

  /// Tried when [imageType] isn't available (e.g. Backdrop → Primary).
  final String? fallbackType;

  /// Display width in logical pixels (used to pick the requested size).
  final double width;
  final double radius;
  final String? label;
  final BoxFit fit;

  /// Off in widget tests, which have no image cache plugins or network.
  static bool loadImages = true;

  @override
  Widget build(BuildContext context) {
    final client = context.client;
    final dpr = MediaQuery.devicePixelRatioOf(context);
    // Round up to a bucket so nearby sizes share one cached image.
    final px = ((width * dpr / 160).ceil() * 160).clamp(160, 1920);
    final url = client.imageUrl(itemId, type: imageType, width: px);
    Widget child;
    if (url == null || !loadImages) {
      child = _Placeholder(label: label);
    } else {
      child = CachedNetworkImage(
        imageUrl: url,
        cacheKey: client.imageCacheKey(itemId, type: imageType, width: px),
        memCacheWidth: px,
        fit: fit,
        fadeInDuration: const Duration(milliseconds: 160),
        fadeOutDuration: Duration.zero,
        placeholder: (_, _) => const _Placeholder(),
        errorWidget: (_, _, _) => fallbackType != null
            ? ArtImage(
                itemId: itemId,
                imageType: fallbackType!,
                width: width,
                radius: 0,
                label: label,
                fit: fit,
              )
            : _Placeholder(label: label),
      );
    }
    if (radius <= 0) return child;
    return ClipRRect(borderRadius: BorderRadius.circular(radius), child: child);
  }
}

class _Placeholder extends StatelessWidget {
  const _Placeholder({this.label});
  final String? label;

  @override
  Widget build(BuildContext context) {
    final l = label?.trim() ?? '';
    return DecoratedBox(
      decoration: const BoxDecoration(
        gradient: LinearGradient(
          begin: Alignment.topLeft,
          end: Alignment.bottomRight,
          colors: [Palette.surfaceHighest, Palette.surfaceHigh],
        ),
      ),
      child: l.isEmpty
          ? const SizedBox.expand()
          : Center(
              child: Padding(
                padding: const EdgeInsets.all(10),
                child: Text(
                  l,
                  textAlign: TextAlign.center,
                  maxLines: 3,
                  overflow: TextOverflow.ellipsis,
                  style: const TextStyle(
                    color: Palette.textDim,
                    fontWeight: FontWeight.w600,
                  ),
                ),
              ),
            ),
    );
  }
}

/// Coloured dot + text describing the connection.
class ConnectionPill extends StatelessWidget {
  const ConnectionPill({super.key, required this.client});
  final RemoteClient client;

  @override
  Widget build(BuildContext context) {
    final (color, text) = switch (client.phase) {
      ConnectionPhase.connected => (Palette.good, 'Connected'),
      ConnectionPhase.pairing => (Palette.accent, 'Pairing'),
      ConnectionPhase.connecting => (Palette.warn, 'Connecting…'),
      ConnectionPhase.reconnecting => (Palette.warn, 'Reconnecting…'),
      ConnectionPhase.paused => (Palette.textDim, 'Paused'),
      ConnectionPhase.idle => (Palette.textDim, 'Not connected'),
    };
    final busy =
        client.phase == ConnectionPhase.connecting ||
        client.phase == ConnectionPhase.reconnecting;
    return Row(
      mainAxisSize: MainAxisSize.min,
      children: [
        _PulseDot(color: color, pulsing: busy),
        const SizedBox(width: 7),
        Text(
          text,
          style: TextStyle(
            color: color,
            fontSize: 13,
            fontWeight: FontWeight.w600,
          ),
        ),
      ],
    );
  }
}

class _PulseDot extends StatefulWidget {
  const _PulseDot({required this.color, required this.pulsing});
  final Color color;
  final bool pulsing;

  @override
  State<_PulseDot> createState() => _PulseDotState();
}

class _PulseDotState extends State<_PulseDot>
    with SingleTickerProviderStateMixin {
  late final AnimationController _c = AnimationController(
    vsync: this,
    duration: const Duration(milliseconds: 900),
  );

  @override
  void initState() {
    super.initState();
    if (widget.pulsing) _c.repeat(reverse: true);
  }

  @override
  void didUpdateWidget(_PulseDot old) {
    super.didUpdateWidget(old);
    if (widget.pulsing && !_c.isAnimating) {
      _c.repeat(reverse: true);
    } else if (!widget.pulsing && _c.isAnimating) {
      _c.stop();
      _c.value = 1;
    }
  }

  @override
  void dispose() {
    _c.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    return FadeTransition(
      opacity: widget.pulsing
          ? Tween(begin: 0.3, end: 1.0).animate(_c)
          : const AlwaysStoppedAnimation(1),
      child: Container(
        width: 9,
        height: 9,
        decoration: BoxDecoration(
          color: widget.color,
          shape: BoxShape.circle,
          boxShadow: [
            BoxShadow(
              color: widget.color.withValues(alpha: 0.6),
              blurRadius: 8,
            ),
          ],
        ),
      ),
    );
  }
}

/// Rounded, tonal icon button with a label, used across the remote.
class PadButton extends StatelessWidget {
  const PadButton({
    super.key,
    required this.icon,
    required this.onTap,
    this.label,
    this.size = 64,
    this.highlight = false,
    this.onLongPress,
  });

  final IconData icon;
  final String? label;
  final VoidCallback? onTap;
  final VoidCallback? onLongPress;
  final double size;
  final bool highlight;

  @override
  Widget build(BuildContext context) {
    final button = Material(
      color: highlight ? null : Palette.surfaceHigh,
      shape: const CircleBorder(),
      clipBehavior: Clip.antiAlias,
      child: Ink(
        decoration: highlight
            ? const BoxDecoration(
                gradient: Palette.accentGradient,
                shape: BoxShape.circle,
              )
            : null,
        child: InkWell(
          onTap: onTap,
          onLongPress: onLongPress,
          child: SizedBox(
            width: size,
            height: size,
            child: Icon(
              icon,
              size: size * 0.42,
              color: highlight ? Palette.bg : Colors.white,
            ),
          ),
        ),
      ),
    );
    if (label == null) {
      return Semantics(button: true, child: button);
    }
    return Column(
      mainAxisSize: MainAxisSize.min,
      children: [
        Semantics(label: label, button: true, child: button),
        const SizedBox(height: 6),
        Text(
          label!,
          style: const TextStyle(
            fontSize: 12,
            color: Palette.textDim,
            fontWeight: FontWeight.w500,
          ),
        ),
      ],
    );
  }
}

String formatDuration(double seconds) {
  if (seconds.isNaN || seconds < 0) seconds = 0;
  final s = seconds.floor();
  final h = s ~/ 3600;
  final m = (s % 3600) ~/ 60;
  final sec = s % 60;
  String two(int n) => n.toString().padLeft(2, '0');
  return h > 0 ? '$h:${two(m)}:${two(sec)}' : '$m:${two(sec)}';
}

String formatRuntime(double seconds) {
  final mins = (seconds / 60).round();
  if (mins < 60) return '$mins min';
  return '${mins ~/ 60} h ${mins % 60} min';
}

/// Image type and aspect ratio that suit an item in a row or grid.
({String imageType, double aspect}) artFor(MediaItem item) =>
    switch (item.type) {
      'Episode' ||
      'CollectionFolder' ||
      'UserView' ||
      'Video' ||
      'TvChannel' ||
      'Program' ||
      'Folder' => (imageType: 'Primary', aspect: 16 / 9),
      'MusicAlbum' ||
      'Audio' ||
      'MusicArtist' ||
      'Playlist' => (imageType: 'Primary', aspect: 1),
      _ => (imageType: 'Primary', aspect: 2 / 3),
    };

/// Shows desktop errors (not tied to a request) as snack bars.
class ErrorListener extends StatefulWidget {
  const ErrorListener({super.key, required this.child});
  final Widget child;

  @override
  State<ErrorListener> createState() => _ErrorListenerState();
}

class _ErrorListenerState extends State<ErrorListener> {
  StreamSubscription<ErrorMessage>? _sub;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _sub ??= context.client.errors.listen((e) {
      if (!mounted) return;
      ScaffoldMessenger.maybeOf(context)?.showSnackBar(
        SnackBar(
          content: Text(e.message.isEmpty ? e.code : e.message),
          duration: const Duration(seconds: 3),
        ),
      );
    });
  }

  @override
  void dispose() {
    _sub?.cancel();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => widget.child;
}
