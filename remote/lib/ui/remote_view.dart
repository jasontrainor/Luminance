import 'dart:async';
import 'dart:math';

import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import '../connection/remote_client.dart';
import '../protocol/messages.dart';
import 'app_scope.dart';
import 'theme.dart';
import 'widgets.dart';

/// The remote control tab: D-pad or touchpad, system buttons, volume.
class RemoteView extends StatelessWidget {
  const RemoteView({super.key});

  @override
  Widget build(BuildContext context) {
    final s = context.services;
    final client = s.client;
    void nav(NavAction a) {
      HapticFeedback.lightImpact();
      client.nav(a);
    }

    return LayoutBuilder(
      builder: (context, box) {
        final padSize = min(
          box.maxWidth - 48,
          box.maxHeight - 250,
        ).clamp(200.0, 340.0);
        return SingleChildScrollView(
          physics: const ClampingScrollPhysics(),
          child: ConstrainedBox(
            constraints: BoxConstraints(minHeight: box.maxHeight),
            child: Column(
              mainAxisAlignment: MainAxisAlignment.spaceEvenly,
              children: [
                const SizedBox(height: 4),
                Row(
                  mainAxisAlignment: MainAxisAlignment.spaceEvenly,
                  children: [
                    PadButton(
                      icon: Icons.arrow_back_rounded,
                      label: 'Back',
                      size: 58,
                      onTap: () => nav(NavAction.back),
                    ),
                    PadButton(
                      icon: Icons.home_rounded,
                      label: 'Home',
                      size: 58,
                      onTap: () => nav(NavAction.home),
                    ),
                    PadButton(
                      icon: Icons.menu_rounded,
                      label: 'Menu',
                      size: 58,
                      onTap: () => nav(NavAction.menu),
                    ),
                    PadButton(
                      icon: Icons.keyboard_rounded,
                      label: 'Type',
                      size: 58,
                      onTap: () => _openKeyboard(context, client),
                    ),
                  ],
                ),
                const SizedBox(height: 12),
                ListenableBuilder(
                  listenable: s.settings,
                  builder: (context, _) => Column(
                    children: [
                      AnimatedSwitcher(
                        duration: const Duration(milliseconds: 200),
                        child: s.settings.touchpad
                            ? Touchpad(
                                key: const ValueKey('touch'),
                                size: padSize,
                                onNav: nav,
                              )
                            : DPad(
                                key: const ValueKey('dpad'),
                                size: padSize,
                                onNav: nav,
                              ),
                      ),
                      const SizedBox(height: 10),
                      TextButton.icon(
                        onPressed: () =>
                            s.settings.setTouchpad(!s.settings.touchpad),
                        icon: Icon(
                          s.settings.touchpad
                              ? Icons.gamepad_rounded
                              : Icons.touch_app_rounded,
                          size: 18,
                        ),
                        label: Text(
                          s.settings.touchpad ? 'Use D-pad' : 'Use touchpad',
                        ),
                        style: TextButton.styleFrom(
                          foregroundColor: Palette.textDim,
                        ),
                      ),
                    ],
                  ),
                ),
                const SizedBox(height: 8),
                Padding(
                  padding: const EdgeInsets.symmetric(horizontal: 24),
                  child: Row(
                    mainAxisAlignment: MainAxisAlignment.spaceBetween,
                    children: [
                      _VolumeRocker(client: client),
                      ValueListenableBuilder(
                        valueListenable: client.state,
                        builder: (context, st, _) => PadButton(
                          icon: st?.nowPlaying?.paused == false
                              ? Icons.pause_rounded
                              : Icons.play_arrow_rounded,
                          size: 72,
                          highlight: true,
                          onTap: () {
                            HapticFeedback.mediumImpact();
                            client.playPause();
                          },
                        ),
                      ),
                    ],
                  ),
                ),
                const SizedBox(height: 16),
              ],
            ),
          ),
        );
      },
    );
  }
}

Future<void> _openKeyboard(BuildContext context, RemoteClient client) {
  return showModalBottomSheet<void>(
    context: context,
    isScrollControlled: true,
    builder: (context) => Padding(
      padding: EdgeInsets.only(
        bottom: MediaQuery.viewInsetsOf(context).bottom + 16,
        left: 20,
        right: 20,
      ),
      child: _KeyboardSheet(client: client),
    ),
  );
}

class _KeyboardSheet extends StatefulWidget {
  const _KeyboardSheet({required this.client});
  final RemoteClient client;

  @override
  State<_KeyboardSheet> createState() => _KeyboardSheetState();
}

class _KeyboardSheetState extends State<_KeyboardSheet> {
  final _c = TextEditingController();

  @override
  void dispose() {
    _c.dispose();
    super.dispose();
  }

  void _send() {
    final t = _c.text;
    if (t.isEmpty) return;
    HapticFeedback.lightImpact();
    widget.client.text(t);
    Navigator.pop(context);
  }

  @override
  Widget build(BuildContext context) {
    return Column(
      mainAxisSize: MainAxisSize.min,
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        const Text(
          'Type on the TV',
          style: TextStyle(fontSize: 18, fontWeight: FontWeight.w700),
        ),
        const SizedBox(height: 4),
        const Text(
          'Goes into the focused text field, such as search.',
          style: TextStyle(color: Palette.textDim),
        ),
        const SizedBox(height: 14),
        Row(
          children: [
            Expanded(
              child: TextField(
                controller: _c,
                autofocus: true,
                textInputAction: TextInputAction.send,
                onSubmitted: (_) => _send(),
                decoration: const InputDecoration(
                  hintText: 'Search text',
                  prefixIcon: Icon(Icons.search_rounded),
                ),
              ),
            ),
            const SizedBox(width: 10),
            IconButton.filled(
              onPressed: _send,
              iconSize: 26,
              padding: const EdgeInsets.all(14),
              icon: const Icon(Icons.send_rounded),
            ),
          ],
        ),
      ],
    );
  }
}

class _VolumeRocker extends StatelessWidget {
  const _VolumeRocker({required this.client});
  final RemoteClient client;

  @override
  Widget build(BuildContext context) {
    return ValueListenableBuilder(
      valueListenable: client.state,
      builder: (context, state, _) {
        final np = state?.nowPlaying;
        final muted = np?.muted ?? false;
        return Container(
          height: 64,
          decoration: BoxDecoration(
            color: Palette.surfaceHigh,
            borderRadius: BorderRadius.circular(32),
          ),
          child: Row(
            mainAxisSize: MainAxisSize.min,
            children: [
              _RockerButton(
                icon: Icons.remove_rounded,
                onTap: () => client.changeVolume(-5),
              ),
              InkResponse(
                onTap: () {
                  HapticFeedback.mediumImpact();
                  client.toggleMute();
                },
                radius: 28,
                child: SizedBox(
                  width: 56,
                  child: Column(
                    mainAxisAlignment: MainAxisAlignment.center,
                    children: [
                      Icon(
                        muted
                            ? Icons.volume_off_rounded
                            : Icons.volume_up_rounded,
                        color: muted ? Palette.bad : Colors.white,
                      ),
                      if (np != null)
                        Text(
                          muted ? 'Muted' : '${np.volume}',
                          style: const TextStyle(
                            fontSize: 11,
                            color: Palette.textDim,
                          ),
                        ),
                    ],
                  ),
                ),
              ),
              _RockerButton(
                icon: Icons.add_rounded,
                onTap: () => client.changeVolume(5),
              ),
            ],
          ),
        );
      },
    );
  }
}

class _RockerButton extends StatelessWidget {
  const _RockerButton({required this.icon, required this.onTap});
  final IconData icon;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    return _Repeater(
      onFire: () {
        HapticFeedback.selectionClick();
        onTap();
      },
      child: SizedBox(width: 60, height: 64, child: Icon(icon, size: 28)),
    );
  }
}

/// Fires once on press, then repeats while held.
class _Repeater extends StatefulWidget {
  const _Repeater({required this.onFire, required this.child});
  final VoidCallback onFire;
  final Widget child;

  @override
  State<_Repeater> createState() => _RepeaterState();
}

class _RepeaterState extends State<_Repeater> {
  Timer? _delay;
  Timer? _repeat;
  bool _down = false;

  void _start() {
    widget.onFire();
    setState(() => _down = true);
    _delay = Timer(const Duration(milliseconds: 420), () {
      _repeat = Timer.periodic(
        const Duration(milliseconds: 130),
        (_) => widget.onFire(),
      );
    });
  }

  void _stop() {
    _delay?.cancel();
    _repeat?.cancel();
    if (mounted) setState(() => _down = false);
  }

  @override
  void dispose() {
    _delay?.cancel();
    _repeat?.cancel();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    return Listener(
      onPointerDown: (_) => _start(),
      onPointerUp: (_) => _stop(),
      onPointerCancel: (_) => _stop(),
      child: AnimatedOpacity(
        duration: const Duration(milliseconds: 80),
        opacity: _down ? 0.55 : 1,
        child: widget.child,
      ),
    );
  }
}

// ---------------------------------------------------------------- D-pad

/// Round D-pad: four wedges plus a centre OK. Holding a direction repeats.
class DPad extends StatefulWidget {
  const DPad({super.key, required this.size, required this.onNav});
  final double size;
  final ValueChanged<NavAction> onNav;

  @override
  State<DPad> createState() => _DPadState();
}

class _DPadState extends State<DPad> {
  NavAction? _pressed;
  Timer? _delay;
  Timer? _repeat;

  NavAction _hit(Offset p) {
    final r = widget.size / 2;
    final d = p - Offset(r, r);
    if (d.distance < r * 0.36) return NavAction.select;
    final a = atan2(d.dy, d.dx); // 0 = right, pi/2 = down
    if (a >= -pi / 4 && a < pi / 4) return NavAction.right;
    if (a >= pi / 4 && a < 3 * pi / 4) return NavAction.down;
    if (a >= -3 * pi / 4 && a < -pi / 4) return NavAction.up;
    return NavAction.left;
  }

  void _down(Offset p) {
    final a = _hit(p);
    setState(() => _pressed = a);
    if (a == NavAction.select) {
      HapticFeedback.mediumImpact();
    }
    widget.onNav(a);
    if (a != NavAction.select) {
      _delay = Timer(const Duration(milliseconds: 450), () {
        _repeat = Timer.periodic(
          const Duration(milliseconds: 110),
          (_) => widget.onNav(a),
        );
      });
    }
  }

  void _up() {
    _delay?.cancel();
    _repeat?.cancel();
    if (mounted) setState(() => _pressed = null);
  }

  @override
  void dispose() {
    _delay?.cancel();
    _repeat?.cancel();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final s = widget.size;
    return Semantics(
      label: 'Direction pad',
      child: Listener(
        onPointerDown: (e) => _down(e.localPosition),
        onPointerUp: (_) => _up(),
        onPointerCancel: (_) => _up(),
        child: SizedBox(
          width: s,
          height: s,
          child: Stack(
            children: [
              Positioned.fill(
                child: CustomPaint(painter: _DPadPainter(_pressed)),
              ),
              for (final (a, icon, align) in const [
                (
                  NavAction.up,
                  Icons.keyboard_arrow_up_rounded,
                  Alignment(0, -0.78),
                ),
                (
                  NavAction.down,
                  Icons.keyboard_arrow_down_rounded,
                  Alignment(0, 0.78),
                ),
                (
                  NavAction.left,
                  Icons.keyboard_arrow_left_rounded,
                  Alignment(-0.78, 0),
                ),
                (
                  NavAction.right,
                  Icons.keyboard_arrow_right_rounded,
                  Alignment(0.78, 0),
                ),
              ])
                Align(
                  alignment: align,
                  child: Icon(
                    icon,
                    size: s * 0.15,
                    color: _pressed == a ? Colors.white : Palette.textDim,
                  ),
                ),
              Center(
                child: AnimatedScale(
                  duration: const Duration(milliseconds: 90),
                  scale: _pressed == NavAction.select ? 0.93 : 1,
                  child: Container(
                    width: s * 0.36,
                    height: s * 0.36,
                    decoration: BoxDecoration(
                      shape: BoxShape.circle,
                      gradient: Palette.accentGradient,
                      boxShadow: [
                        BoxShadow(
                          color: Palette.accent.withValues(
                            alpha: _pressed == NavAction.select ? 0.55 : 0.25,
                          ),
                          blurRadius: 28,
                        ),
                      ],
                    ),
                    alignment: Alignment.center,
                    child: Text(
                      'OK',
                      style: TextStyle(
                        color: Palette.bg,
                        fontSize: s * 0.075,
                        fontWeight: FontWeight.w800,
                        letterSpacing: 1,
                      ),
                    ),
                  ),
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }
}

class _DPadPainter extends CustomPainter {
  _DPadPainter(this.pressed);
  final NavAction? pressed;

  @override
  void paint(Canvas canvas, Size size) {
    final c = size.center(Offset.zero);
    final r = size.width / 2;
    final ring = Paint()
      ..shader = const RadialGradient(
        colors: [Palette.surfaceHighest, Palette.surfaceHigh],
        stops: [0.4, 1],
      ).createShader(Rect.fromCircle(center: c, radius: r));
    canvas.drawCircle(c, r, ring);
    canvas.drawCircle(
      c,
      r - 0.75,
      Paint()
        ..style = PaintingStyle.stroke
        ..strokeWidth = 1.5
        ..color = Palette.outline,
    );

    // Diagonal separators.
    final sep = Paint()
      ..color = Palette.bg.withValues(alpha: 0.6)
      ..strokeWidth = 2;
    for (var k = 0; k < 4; k++) {
      final a = pi / 4 + k * pi / 2;
      canvas.drawLine(
        c + Offset(cos(a), sin(a)) * r * 0.42,
        c + Offset(cos(a), sin(a)) * r * 0.98,
        sep,
      );
    }

    final p = pressed;
    if (p != null && p != NavAction.select) {
      final start = switch (p) {
        NavAction.right => -pi / 4,
        NavAction.down => pi / 4,
        NavAction.left => 3 * pi / 4,
        _ => -3 * pi / 4,
      };
      final glow = Paint()
        ..shader = RadialGradient(
          colors: [
            Palette.accent.withValues(alpha: 0.0),
            Palette.accent.withValues(alpha: 0.32),
          ],
          stops: const [0.35, 1],
        ).createShader(Rect.fromCircle(center: c, radius: r));
      canvas.drawArc(
        Rect.fromCircle(center: c, radius: r - 1),
        start,
        pi / 2,
        true,
        glow,
      );
    }
  }

  @override
  bool shouldRepaint(_DPadPainter old) => old.pressed != pressed;
}

// ---------------------------------------------------------------- touchpad

/// Swipe to move (keeps stepping as you drag), tap for OK.
class Touchpad extends StatefulWidget {
  const Touchpad({super.key, required this.size, required this.onNav});
  final double size;
  final ValueChanged<NavAction> onNav;

  @override
  State<Touchpad> createState() => _TouchpadState();
}

class _TouchpadState extends State<Touchpad> {
  static const _step = 56.0;
  Offset _acc = Offset.zero;
  int _steps = 0;
  Offset? _finger;
  NavAction? _last;

  void _emit(NavAction a) {
    HapticFeedback.lightImpact();
    setState(() => _last = a);
    widget.onNav(a);
  }

  @override
  Widget build(BuildContext context) {
    final w = min(widget.size * 1.15, MediaQuery.sizeOf(context).width - 40);
    return GestureDetector(
      behavior: HitTestBehavior.opaque,
      onTap: () {
        HapticFeedback.mediumImpact();
        _emit(NavAction.select);
      },
      onLongPress: () {
        HapticFeedback.heavyImpact();
        _emit(NavAction.menu);
      },
      onPanStart: (d) => setState(() {
        _acc = Offset.zero;
        _steps = 0;
        _finger = d.localPosition;
      }),
      onPanUpdate: (d) {
        setState(() => _finger = d.localPosition);
        _acc += d.delta;
        while (_acc.distance >= _step) {
          final horizontal = _acc.dx.abs() > _acc.dy.abs();
          final NavAction a;
          if (horizontal) {
            a = _acc.dx > 0 ? NavAction.right : NavAction.left;
            _acc = Offset(_acc.dx - _step * _acc.dx.sign, _acc.dy * 0.5);
          } else {
            a = _acc.dy > 0 ? NavAction.down : NavAction.up;
            _acc = Offset(_acc.dx * 0.5, _acc.dy - _step * _acc.dy.sign);
          }
          _steps++;
          _emit(a);
        }
      },
      onPanEnd: (d) {
        final v = d.velocity.pixelsPerSecond;
        if (_steps == 0 && v.distance > 250) {
          _emit(
            v.dx.abs() > v.dy.abs()
                ? (v.dx > 0 ? NavAction.right : NavAction.left)
                : (v.dy > 0 ? NavAction.down : NavAction.up),
          );
        }
        setState(() => _finger = null);
      },
      child: Container(
        width: w,
        height: widget.size,
        decoration: BoxDecoration(
          borderRadius: BorderRadius.circular(32),
          gradient: const LinearGradient(
            begin: Alignment.topCenter,
            end: Alignment.bottomCenter,
            colors: [Palette.surfaceHighest, Palette.surfaceHigh],
          ),
          border: Border.all(color: Palette.outline),
        ),
        child: Stack(
          children: [
            Center(
              child: Column(
                mainAxisSize: MainAxisSize.min,
                children: [
                  Icon(
                    switch (_last) {
                      NavAction.up => Icons.north_rounded,
                      NavAction.down => Icons.south_rounded,
                      NavAction.left => Icons.west_rounded,
                      NavAction.right => Icons.east_rounded,
                      NavAction.select => Icons.radio_button_checked_rounded,
                      NavAction.menu => Icons.menu_rounded,
                      _ => Icons.swipe_rounded,
                    },
                    size: 40,
                    color: Palette.outline,
                  ),
                  const SizedBox(height: 10),
                  const Text(
                    'Swipe to move · tap for OK\nhold for menu',
                    textAlign: TextAlign.center,
                    style: TextStyle(color: Palette.textDim, height: 1.4),
                  ),
                ],
              ),
            ),
            if (_finger != null)
              Positioned(
                left: _finger!.dx - 30,
                top: _finger!.dy - 30,
                child: IgnorePointer(
                  child: Container(
                    width: 60,
                    height: 60,
                    decoration: BoxDecoration(
                      shape: BoxShape.circle,
                      color: Palette.accent.withValues(alpha: 0.18),
                      border: Border.all(
                        color: Palette.accent.withValues(alpha: 0.6),
                        width: 2,
                      ),
                    ),
                  ),
                ),
              ),
          ],
        ),
      ),
    );
  }
}
