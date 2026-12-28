import 'dart:math' as math;

import 'package:flutter/physics.dart';
import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import 'theme.dart';

/// The letters down the side, in the order the lists sort.
const alphabet = '#ABCDEFGHIJKLMNOPQRSTUVWXYZ';

/// Room a list leaves at its right edge for the letters.
const alphabetWidth = 26.0;

/// Where each letter of [alphabet] starts, from the desktop's `letters` answer: -1 where
/// nothing is filed under it.
List<int> letterStarts(Map<String, int> letters) => [
  for (final l in alphabet.split('')) letters[l] ?? -1,
];

/// The letter nearest to [at] that has something under it, or -1 when none has.
int nearestLetter(List<int> starts, int at) {
  var best = -1;
  for (var i = 0; i < starts.length; i++) {
    if (starts[i] < 0) continue;
    if (best < 0 || (i - at).abs() < (best - at).abs()) best = i;
  }
  return best;
}

/// The letter the item at [index] is filed under, going by where each letter starts.
int letterOfIndex(List<int> starts, int index) {
  var at = -1;
  for (var i = 0; i < starts.length; i++) {
    if (starts[i] >= 0 && starts[i] <= index) {
      if (at < 0 || starts[i] >= starts[at]) at = i;
    }
  }
  return at;
}

/// Where the letters sit down the strip: evenly, but never so far apart that a tall screen
/// strings them out.
class _Spots {
  _Spots(double height) {
    step = ((height - 2 * _margin) / alphabet.length).clamp(1.0, 28.0);
    top = (height - step * alphabet.length) / 2;
  }
  static const _margin = 14.0;
  late final double step;
  late final double top;
  double y(int i) => top + (i + 0.5) * step;
  int at(double y) =>
      ((y - top) / step - 0.5).round().clamp(0, alphabet.length - 1);
}

/// The alphabet down a list's right edge. Touching or dragging along it jumps to a letter,
/// and the letters bend out around the thumb, so the one picked sits at its tip, never under
/// it. (The same scroller as Resonance's phone app.)
///
/// Put it over the list in a [Stack] filling the list's area. [starts] is where each letter
/// begins (see [letterStarts]), [first] the first item on screen, [scrollTo] jumps to an
/// item; [repaint] (the list's scroll controller) keeps the current letter in step.
class AlphabetScroller extends StatefulWidget {
  const AlphabetScroller({
    super.key,
    required this.starts,
    required this.total,
    required this.first,
    required this.scrollTo,
    this.repaint,
  });
  final List<int> starts;
  final int total;
  final int Function() first;
  final void Function(int index) scrollTo;
  final Listenable? repaint;

  /// Whether a list of [total] items with these [starts] gets a scroller at all.
  static bool worthShowing(List<int>? starts, int total) =>
      starts != null && total >= 30 && starts.where((s) => s >= 0).length >= 2;

  @override
  State<AlphabetScroller> createState() => _AlphabetScrollerState();
}

class _AlphabetScrollerState extends State<AlphabetScroller>
    with SingleTickerProviderStateMixin {
  /// 0 resting, 1 bent out around the thumb (springs past it a little).
  late final AnimationController _bend = AnimationController.unbounded(
    vsync: this,
  );
  static final _spring = SpringDescription.withDampingRatio(
    mass: 1,
    stiffness: 600,
    ratio: 0.65,
  );

  /// dx is how far in from the right edge.
  Offset _thumb = Offset.zero;
  bool _touching = false;
  double _height = 0;
  int _picked = -1;

  @override
  void dispose() {
    _bend.dispose();
    super.dispose();
  }

  void _springTo(double target) => _bend.animateWith(
    SpringSimulation(_spring, _bend.value, target, _bend.velocity),
  );

  void _move(Offset local, double stripWidth) {
    final wasTouching = _touching;
    setState(() {
      _thumb = Offset(stripWidth - local.dx, local.dy);
      _touching = true;
    });
    if (!wasTouching) _springTo(1);
    final picked = _height > 0
        ? nearestLetter(widget.starts, _Spots(_height).at(_thumb.dy))
        : -1;
    if (picked != _picked) {
      final before = _picked;
      _picked = picked;
      if (picked >= 0) {
        HapticFeedback.selectionClick();
        if (before < 0 || widget.starts[before] != widget.starts[picked]) {
          widget.scrollTo(widget.starts[picked]);
        }
      }
    }
  }

  void _end() {
    if (!_touching) return;
    setState(() {
      _touching = false;
      _picked = -1;
    });
    _springTo(0);
  }

  int _current() {
    final l = letterOfIndex(widget.starts, widget.first());
    return l < 0 ? 0 : l;
  }

  @override
  Widget build(BuildContext context) {
    if (!AlphabetScroller.worthShowing(widget.starts, widget.total)) {
      return const SizedBox.shrink();
    }
    return LayoutBuilder(
      builder: (context, box) {
        _height = box.maxHeight;
        const stripWidth = alphabetWidth + 4;
        return Stack(
          children: [
            Positioned.fill(
              child: IgnorePointer(
                child: CustomPaint(
                  painter: _LettersPainter(
                    starts: widget.starts,
                    bend: _bend,
                    thumb: _thumb,
                    picked: _picked,
                    current: _current,
                    fontFamily: DefaultTextStyle.of(context).style.fontFamily,
                    repaint: Listenable.merge([_bend, ?widget.repaint]),
                  ),
                ),
              ),
            ),
            Positioned(
              top: 0,
              bottom: 0,
              right: 0,
              width: stripWidth,
              child: Semantics(
                label: 'Jump to a letter',
                value: alphabet[_current()],
                increasedValue:
                    alphabet[math.min(_current() + 1, alphabet.length - 1)],
                decreasedValue: alphabet[math.max(_current() - 1, 0)],
                onIncrease: () => _step(1),
                onDecrease: () => _step(-1),
                child: Listener(
                  behavior: HitTestBehavior.opaque,
                  onPointerDown: (e) => _move(e.localPosition, stripWidth),
                  onPointerMove: (e) => _move(e.localPosition, stripWidth),
                  onPointerUp: (_) => _end(),
                  onPointerCancel: (_) => _end(),
                  // Keeps a drag along the letters from also scrolling the list behind.
                  child: GestureDetector(
                    behavior: HitTestBehavior.opaque,
                    onVerticalDragStart: (_) {},
                    onVerticalDragUpdate: (_) {},
                    onHorizontalDragUpdate: (_) {},
                  ),
                ),
              ),
            ),
          ],
        );
      },
    );
  }

  /// For screen readers: the next letter with something under it, up or down.
  void _step(int dir) {
    var i = _current() + dir;
    while (i >= 0 && i < alphabet.length && widget.starts[i] < 0) {
      i += dir;
    }
    if (i >= 0 && i < alphabet.length) {
      widget.scrollTo(widget.starts[i]);
      setState(() {});
    }
  }
}

class _LettersPainter extends CustomPainter {
  _LettersPainter({
    required this.starts,
    required this.bend,
    required this.thumb,
    required this.picked,
    required this.current,
    required this.fontFamily,
    required Listenable repaint,
  }) : super(repaint: repaint);

  final List<int> starts;
  final Animation<double> bend;
  final Offset thumb;
  final int picked;
  final int Function() current;
  final String? fontFamily;

  static const _text1 = Colors.white;
  static const _text2 = Color(0xFFAAB0BC);
  static const _text3 = Color(0xFF6C7383);
  static final Map<(int, Color, String?), TextPainter> _glyphs = {};

  TextPainter _glyph(int i, Color color, bool bubble) =>
      _glyphs.putIfAbsent((i, color, fontFamily), () {
        final p = TextPainter(
          text: TextSpan(
            text: alphabet[i],
            style: TextStyle(
              color: color,
              fontFamily: fontFamily,
              fontSize: 11,
              fontWeight: FontWeight.w700,
              // The letters float over the list: a soft shadow keeps them readable on
              // a bright poster.
              shadows: bubble
                  ? null
                  : const [
                      Shadow(
                        color: Colors.black,
                        offset: Offset(0, 0.5),
                        blurRadius: 3,
                      ),
                    ],
            ),
          ),
          textDirection: TextDirection.ltr,
        )..layout();
        return p;
      });

  @override
  void paint(Canvas canvas, Size size) {
    final spots = _Spots(size.height);
    final b = bend.value;
    final shown = b.clamp(0.0, 1.0);
    // How far the curve reaches: past the thumb's tip, following it when it moves in from
    // the edge.
    const rest = alphabetWidth / 2;
    final reach = (thumb.dx + 58 - rest).clamp(0.0, size.width * 0.6) * b;
    const half = 125.0;
    double bell(double d) =>
        d.abs() >= half ? 0 : (1 + math.cos(math.pi * d / half)) / 2;
    double curveX(double y) => size.width - rest - reach * bell(y - thumb.dy);

    final here = picked >= 0 ? picked : current();
    // On a short screen (landscape) there's only room for every second or third letter.
    final every = math.max(1, (12 / spots.step).ceil());
    for (var i = 0; i < alphabet.length; i++) {
      if (i != here &&
          (i % every != 0 || (here >= 0 && (i - here).abs() < every))) {
        continue;
      }
      final d = spots.y(i) - thumb.dy;
      final near = bell(d) * b;
      // Near the thumb they spread out along the curve as well as growing.
      final y = spots.y(i) + d * 0.35 * near;
      final c = Offset(curveX(y), y);
      final bubble = i == picked;
      if (bubble) {
        canvas.drawCircle(c, 18 * shown, Paint()..color = Palette.accent);
      }
      final Color color;
      if (bubble) {
        color = Palette.bg;
      } else if (starts[i] < 0) {
        color = _text3.withValues(alpha: 0.45);
      } else if (i == here) {
        color = Palette.accent;
      } else {
        // Quantised so the glyph cache stays small.
        color = Color.lerp(
          _text2,
          _text1,
          (near.clamp(0.0, 1.0) * 8).round() / 8,
        )!;
      }
      final g = _glyph(i, color, bubble);
      final scale = bubble ? 1 + shown : 1 + 0.6 * math.max(near, 0);
      canvas.save();
      canvas.translate(c.dx, c.dy);
      canvas.scale(scale);
      g.paint(canvas, Offset(-g.width / 2, -g.height / 2));
      canvas.restore();
    }
  }

  @override
  bool shouldRepaint(_LettersPainter old) =>
      old.thumb != thumb ||
      old.picked != picked ||
      !identical(old.starts, starts);
}
