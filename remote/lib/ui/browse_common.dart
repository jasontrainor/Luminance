import 'dart:async';

import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import '../connection/remote_client.dart';
import '../protocol/messages.dart';
import 'app_scope.dart';
import 'item_page.dart';
import 'library_page.dart';
import 'theme.dart';
import 'widgets.dart';

/// Runs [load] once connected; shows a spinner, an error with retry, or [builder]. Retries
/// by itself when the connection comes back.
class Loader<T> extends StatefulWidget {
  const Loader({
    super.key,
    required this.load,
    required this.builder,
    this.loading,
  });
  final Future<T> Function(RemoteClient) load;
  final Widget Function(BuildContext, T, Future<void> Function() reload)
  builder;
  final Widget? loading;

  @override
  State<Loader<T>> createState() => _LoaderState<T>();
}

class _LoaderState<T> extends State<Loader<T>> {
  late final RemoteClient _client = context.client;
  T? _data;
  Object? _error;
  bool _busy = false;

  @override
  void initState() {
    super.initState();
    _client.addListener(_onClient);
    _run();
  }

  @override
  void dispose() {
    _client.removeListener(_onClient);
    super.dispose();
  }

  void _onClient() {
    if (_client.isConnected && _data == null && !_busy) _run();
  }

  Future<void> _run() async {
    if (!_client.isConnected) return;
    setState(() {
      _busy = true;
      _error = null;
    });
    try {
      final d = await widget.load(_client);
      if (!mounted) return;
      setState(() {
        _data = d;
        _busy = false;
      });
    } catch (e) {
      if (!mounted) return;
      setState(() {
        _error = e;
        _busy = false;
      });
    }
  }

  @override
  Widget build(BuildContext context) {
    final d = _data;
    if (d != null) return widget.builder(context, d, _run);
    if (_error != null && !_busy) {
      return ErrorState(error: _error!, onRetry: _run);
    }
    return widget.loading ??
        const Center(child: CircularProgressIndicator(strokeWidth: 2.6));
  }
}

class ErrorState extends StatelessWidget {
  const ErrorState({super.key, required this.error, required this.onRetry});
  final Object error;
  final VoidCallback onRetry;

  @override
  Widget build(BuildContext context) {
    var msg = error.toString();
    if (error is RemoteRequestException &&
        (error as RemoteRequestException).error.code ==
            ErrorCodes.unavailable) {
      msg = 'The desktop isn\'t signed in to Jellyfin yet.';
    } else if (error is TimeoutException) {
      msg = 'The desktop didn\'t answer in time.';
    }
    return Center(
      child: Padding(
        padding: const EdgeInsets.all(32),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          children: [
            const Icon(
              Icons.cloud_off_rounded,
              size: 44,
              color: Palette.textDim,
            ),
            const SizedBox(height: 14),
            Text(msg, textAlign: TextAlign.center),
            const SizedBox(height: 16),
            FilledButton.tonal(
              onPressed: onRetry,
              child: const Text('Try again'),
            ),
          ],
        ),
      ),
    );
  }
}

/// Opens an item the way the TV does: films, shows and episodes on their own page,
/// libraries and folders as a grid.
void openItem(BuildContext context, MediaItem item) {
  HapticFeedback.selectionClick();
  final Widget page = switch (item.type) {
    'Movie' ||
    'Series' ||
    'Season' ||
    'Episode' ||
    'Video' ||
    'MusicVideo' ||
    'Trailer' => ItemPage(item: item),
    _ when item.hasChildren => LibraryPage(parent: item),
    _ => ItemPage(item: item),
  };
  Navigator.of(context).push(MaterialPageRoute(builder: (_) => page));
}

/// Plays on the desktop; a note if the phone isn't connected. The Now Playing bar
/// updating is the feedback otherwise.
void playOnDesktop(
  BuildContext context,
  String itemId, {
  required bool resume,
}) {
  HapticFeedback.mediumImpact();
  final client = context.client;
  client.forgetDetails(itemId);
  if (!client.playItem(itemId, resume: resume)) {
    ScaffoldMessenger.maybeOf(context)?.showSnackBar(
      const SnackBar(
        content: Text('Not connected to the desktop'),
        duration: Duration(seconds: 2),
      ),
    );
  }
}

String? subtitleOf(MediaItem i) =>
    i.subtitle ?? (i.year != null ? '${i.year}' : null);

/// A card as on the TV: artwork (radius 10) with the watched tick, unwatched count and
/// progress line, then the title and a faint subtitle.
class ItemCard extends StatelessWidget {
  const ItemCard({
    super.key,
    required this.item,
    required this.aspect,
    this.onTap,
  });
  final MediaItem item;
  final double aspect;
  final VoidCallback? onTap;

  @override
  Widget build(BuildContext context) {
    return Pressable(
      onTap: onTap ?? () => openItem(context, item),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          AspectRatio(
            aspectRatio: aspect,
            child: CardArt(item: item, label: item.name),
          ),
          const SizedBox(height: 7),
          Text(
            item.name,
            maxLines: 1,
            overflow: TextOverflow.ellipsis,
            style: const TextStyle(fontWeight: FontWeight.w600, fontSize: 13.5),
          ),
          if (subtitleOf(item) case final s?)
            Text(
              s,
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
              style: const TextStyle(color: Palette.textFaint, fontSize: 12),
            ),
        ],
      ),
    );
  }
}

/// An item's picture with its badges: watched ✓, unwatched count, progress line.
class CardArt extends StatelessWidget {
  const CardArt({
    super.key,
    required this.item,
    this.label,
    this.imageType = 'Primary',
  });
  final MediaItem item;
  final String? label;
  final String imageType;

  @override
  Widget build(BuildContext context) {
    final p = item.progress;
    final unplayed = item.unplayed ?? 0;
    return Stack(
      fit: StackFit.expand,
      children: [
        LayoutBuilder(
          builder: (context, box) => ArtImage(
            itemId: item.id,
            imageType: imageType,
            fallbackType: imageType == 'Primary' ? null : 'Primary',
            width: box.maxWidth,
            radius: 10,
            label: label,
          ),
        ),
        if (item.played == true)
          const Positioned(top: 6, right: 6, child: WatchedTick())
        else if (unplayed > 0)
          Positioned(
            top: 6,
            right: 6,
            child: Container(
              height: 22,
              constraints: const BoxConstraints(minWidth: 22),
              padding: const EdgeInsets.symmetric(horizontal: 7),
              alignment: Alignment.center,
              decoration: BoxDecoration(
                color: Palette.accent,
                borderRadius: BorderRadius.circular(11),
              ),
              child: Text(
                '$unplayed',
                style: const TextStyle(
                  color: Palette.bg,
                  fontSize: 12,
                  fontWeight: FontWeight.w800,
                ),
              ),
            ),
          ),
        if (p != null && p > 0 && p < 1)
          Positioned(
            left: 0,
            right: 0,
            bottom: 0,
            child: ProgressLine(value: p),
          ),
      ],
    );
  }
}

/// The good-green watched ✓.
class WatchedTick extends StatelessWidget {
  const WatchedTick({super.key, this.size = 22});
  final double size;

  @override
  Widget build(BuildContext context) => Container(
    width: size,
    height: size,
    decoration: const BoxDecoration(
      color: Palette.good,
      shape: BoxShape.circle,
    ),
    child: Icon(Icons.check_rounded, size: size * 0.7, color: Palette.bg),
  );
}

/// Watched progress along the bottom of a picture: a dark track with the brand gradient.
class ProgressLine extends StatelessWidget {
  const ProgressLine({super.key, required this.value, this.height = 5});
  final double value;
  final double height;

  @override
  Widget build(BuildContext context) => ClipRRect(
    borderRadius: const BorderRadius.vertical(bottom: Radius.circular(10)),
    child: Container(
      height: height,
      color: const Color(0x80000000),
      alignment: Alignment.centerLeft,
      child: FractionallySizedBox(
        widthFactor: value.clamp(0.0, 1.0),
        heightFactor: 1,
        child: const DecoratedBox(
          decoration: BoxDecoration(gradient: Palette.progress),
        ),
      ),
    ),
  );
}

/// A fully rounded button as on the TV: translucent white, or the brand gradient for the
/// main action.
class PillButton extends StatelessWidget {
  const PillButton({
    super.key,
    required this.label,
    required this.onTap,
    this.icon,
    this.primary = false,
    this.selected = false,
    this.height = 48,
    this.expand = false,
  });
  final String label;
  final IconData? icon;
  final VoidCallback? onTap;
  final bool primary;

  /// On (a toggle such as Watched): accent text and icon.
  final bool selected;
  final double height;
  final bool expand;

  @override
  Widget build(BuildContext context) {
    final fg = primary
        ? Palette.bg
        : selected
        ? Palette.accent
        : Colors.white;
    final radius = BorderRadius.circular(height / 2);
    return Material(
      color: primary ? null : const Color(0x1FFFFFFF),
      borderRadius: radius,
      clipBehavior: Clip.antiAlias,
      child: Ink(
        decoration: primary
            ? BoxDecoration(
                gradient: Palette.accentGradient,
                borderRadius: radius,
              )
            : null,
        child: InkWell(
          onTap: onTap,
          child: Container(
            height: height,
            padding: EdgeInsets.symmetric(horizontal: label.isEmpty ? 0 : 18),
            width: label.isEmpty ? height : null,
            child: Row(
              mainAxisSize: expand ? MainAxisSize.max : MainAxisSize.min,
              mainAxisAlignment: MainAxisAlignment.center,
              children: [
                if (icon != null) Icon(icon, color: fg, size: 22),
                if (icon != null && label.isNotEmpty) const SizedBox(width: 8),
                if (label.isNotEmpty)
                  Flexible(
                    child: Text(
                      label,
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: TextStyle(
                        color: fg,
                        fontSize: 15,
                        fontWeight: FontWeight.w700,
                      ),
                    ),
                  ),
              ],
            ),
          ),
        ),
      ),
    );
  }
}

/// Scales down slightly while pressed.
class Pressable extends StatefulWidget {
  const Pressable({super.key, required this.onTap, required this.child});
  final VoidCallback onTap;
  final Widget child;

  @override
  State<Pressable> createState() => _PressableState();
}

class _PressableState extends State<Pressable> {
  bool _down = false;

  @override
  Widget build(BuildContext context) {
    return GestureDetector(
      onTapDown: (_) => setState(() => _down = true),
      onTapCancel: () => setState(() => _down = false),
      onTapUp: (_) => setState(() => _down = false),
      onTap: widget.onTap,
      child: AnimatedScale(
        scale: _down ? 0.96 : 1,
        duration: const Duration(milliseconds: 100),
        child: widget.child,
      ),
    );
  }
}

/// A round back button in dark glass, for pages that start with a picture.
class GlassBackButton extends StatelessWidget {
  const GlassBackButton({super.key});

  @override
  Widget build(BuildContext context) => Material(
    color: const Color(0xA00B0D12),
    shape: const CircleBorder(side: BorderSide(color: Color(0x30FFFFFF))),
    clipBehavior: Clip.antiAlias,
    child: InkWell(
      onTap: () => Navigator.maybePop(context),
      // Named like the app bar's back button, for screen readers and tests.
      child: const Tooltip(
        message: 'Back',
        child: SizedBox(
          width: 44,
          height: 44,
          child: Icon(Icons.arrow_back_rounded, size: 22),
        ),
      ),
    ),
  );
}

/// A list of choices in a bottom sheet, styled like the TV's side panel: an accent ✓ beside
/// the chosen one. Gives the picked index.
Future<int?> showChoiceSheet(
  BuildContext context, {
  required String title,
  required List<String> options,
  required int selected,
  String? hint,
}) => showModalBottomSheet<int>(
  context: context,
  isScrollControlled: true,
  useSafeArea: true,
  backgroundColor: const Color(0xFF10131B),
  builder: (context) => ConstrainedBox(
    constraints: BoxConstraints(
      maxHeight: MediaQuery.sizeOf(context).height * 0.8,
    ),
    child: ListView(
      shrinkWrap: true,
      padding: EdgeInsets.fromLTRB(
        12,
        4,
        12,
        16 + MediaQuery.viewPaddingOf(context).bottom,
      ),
      children: [
        Padding(
          padding: const EdgeInsets.fromLTRB(12, 0, 12, 4),
          child: Text(
            title,
            style: const TextStyle(fontSize: 20, fontWeight: FontWeight.w700),
          ),
        ),
        if (hint != null)
          Padding(
            padding: const EdgeInsets.fromLTRB(12, 0, 12, 4),
            child: Text(
              hint,
              style: const TextStyle(color: Palette.textFaint, fontSize: 12.5),
            ),
          ),
        const SizedBox(height: 8),
        for (final (i, o) in options.indexed)
          Padding(
            padding: const EdgeInsets.only(bottom: 4),
            child: Material(
              color: Colors.transparent,
              borderRadius: BorderRadius.circular(10),
              clipBehavior: Clip.antiAlias,
              child: InkWell(
                onTap: () {
                  HapticFeedback.selectionClick();
                  Navigator.pop(context, i);
                },
                child: SizedBox(
                  height: 50,
                  child: Row(
                    children: [
                      SizedBox(
                        width: 44,
                        child: i == selected
                            ? const Icon(
                                Icons.check_rounded,
                                color: Palette.accent,
                                size: 22,
                              )
                            : null,
                      ),
                      Expanded(
                        child: Text(
                          o,
                          style: TextStyle(
                            fontSize: 16,
                            fontWeight: i == selected
                                ? FontWeight.w700
                                : FontWeight.w400,
                          ),
                        ),
                      ),
                    ],
                  ),
                ),
              ),
            ),
          ),
      ],
    ),
  ),
);
