import 'dart:math';

import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import '../connection/remote_client.dart';
import 'app_scope.dart';
import 'theme.dart';

/// PIN entry: the desktop shows a 4-digit PIN on the TV.
class PairingView extends StatefulWidget {
  const PairingView({super.key});

  @override
  State<PairingView> createState() => _PairingViewState();
}

class _PairingViewState extends State<PairingView>
    with SingleTickerProviderStateMixin {
  late final RemoteClient _client = context.client;
  String _pin = '';
  String? _lastError;
  late final AnimationController _shake = AnimationController(
    vsync: this,
    duration: const Duration(milliseconds: 420),
  );

  @override
  void initState() {
    super.initState();
    _client.addListener(_onClient);
  }

  @override
  void dispose() {
    _client.removeListener(_onClient);
    _shake.dispose();
    super.dispose();
  }

  void _onClient() {
    final err = _client.pairingError;
    if (err != null && err != _lastError) {
      HapticFeedback.heavyImpact();
      _shake.forward(from: 0);
      setState(() => _pin = '');
    }
    _lastError = err;
  }

  void _digit(String d) {
    if (_client.pairingStep == PairingStep.checking || _pin.length >= 4) return;
    HapticFeedback.lightImpact();
    setState(() => _pin += d);
    if (_pin.length == 4) {
      Future.delayed(const Duration(milliseconds: 120), () {
        if (mounted && _pin.length == 4) _client.confirmPin(_pin);
      });
    }
  }

  void _backspace() {
    if (_pin.isEmpty) return;
    HapticFeedback.selectionClick();
    setState(() => _pin = _pin.substring(0, _pin.length - 1));
  }

  @override
  Widget build(BuildContext context) {
    return ListenableBuilder(
      listenable: _client,
      builder: (context, _) {
        final step = _client.pairingStep;
        final checking = step == PairingStep.checking;
        final waiting = step == PairingStep.requesting;
        final t = Theme.of(context).textTheme;
        return LayoutBuilder(
          builder: (context, box) {
            final keySize = min(
              84.0,
              (box.maxHeight - 330) / 4 - 14,
            ).clamp(52.0, 84.0);
            return Column(
              children: [
                const Spacer(),
                const Icon(Icons.tv_rounded, size: 40, color: Palette.accent),
                const SizedBox(height: 14),
                Text(
                  'Pair with ${_client.desktopName}',
                  textAlign: TextAlign.center,
                  style: t.headlineSmall?.copyWith(fontWeight: FontWeight.w700),
                ),
                const SizedBox(height: 8),
                Text(
                  waiting
                      ? 'Asking the TV for a PIN…'
                      : 'Enter the 4-digit PIN shown on the TV',
                  style: const TextStyle(color: Palette.textDim),
                ),
                const SizedBox(height: 28),
                AnimatedBuilder(
                  animation: _shake,
                  builder: (context, child) => Transform.translate(
                    offset: Offset(
                      sin(_shake.value * pi * 6) * 14 * (1 - _shake.value),
                      0,
                    ),
                    child: child,
                  ),
                  child: Row(
                    mainAxisAlignment: MainAxisAlignment.center,
                    children: [
                      for (var i = 0; i < 4; i++)
                        _PinSlot(
                          digit: i < _pin.length ? _pin[i] : null,
                          active: i == _pin.length && !checking,
                          error: _client.pairingError != null && _pin.isEmpty,
                        ),
                    ],
                  ),
                ),
                SizedBox(
                  height: 44,
                  child: Center(
                    child: checking
                        ? const SizedBox(
                            width: 20,
                            height: 20,
                            child: CircularProgressIndicator(strokeWidth: 2.4),
                          )
                        : Text(
                            _client.pairingError ?? '',
                            textAlign: TextAlign.center,
                            style: const TextStyle(color: Palette.bad),
                          ),
                  ),
                ),
                _Keypad(
                  size: keySize,
                  onDigit: _digit,
                  onBackspace: _backspace,
                ),
                const Spacer(),
                Row(
                  mainAxisAlignment: MainAxisAlignment.center,
                  children: [
                    TextButton(
                      onPressed: () => _client.disconnect(),
                      child: const Text('Choose another'),
                    ),
                    const SizedBox(width: 8),
                    TextButton.icon(
                      onPressed: waiting ? null : _client.requestPairing,
                      icon: const Icon(Icons.refresh_rounded, size: 18),
                      label: const Text('New PIN'),
                    ),
                  ],
                ),
                const SizedBox(height: 16),
              ],
            );
          },
        );
      },
    );
  }
}

class _PinSlot extends StatelessWidget {
  const _PinSlot({
    required this.digit,
    required this.active,
    required this.error,
  });
  final String? digit;
  final bool active;
  final bool error;

  @override
  Widget build(BuildContext context) {
    final border = error
        ? Palette.bad
        : active
        ? Palette.accent
        : digit != null
        ? Palette.accent.withValues(alpha: 0.5)
        : Palette.outline;
    return AnimatedContainer(
      duration: const Duration(milliseconds: 140),
      margin: const EdgeInsets.symmetric(horizontal: 7),
      width: 58,
      height: 70,
      decoration: BoxDecoration(
        color: Palette.surfaceHigh,
        borderRadius: BorderRadius.circular(18),
        border: Border.all(color: border, width: active ? 2.2 : 1.4),
      ),
      alignment: Alignment.center,
      child: AnimatedSwitcher(
        duration: const Duration(milliseconds: 120),
        transitionBuilder: (c, a) => ScaleTransition(scale: a, child: c),
        child: Text(
          digit ?? '',
          key: ValueKey(digit),
          style: const TextStyle(fontSize: 32, fontWeight: FontWeight.w700),
        ),
      ),
    );
  }
}

class _Keypad extends StatelessWidget {
  const _Keypad({
    required this.size,
    required this.onDigit,
    required this.onBackspace,
  });
  final double size;
  final ValueChanged<String> onDigit;
  final VoidCallback onBackspace;

  @override
  Widget build(BuildContext context) {
    Widget key(String d) => _Key(
      size: size,
      onTap: () => onDigit(d),
      child: Text(
        d,
        style: TextStyle(fontSize: size * 0.38, fontWeight: FontWeight.w600),
      ),
    );
    Widget row(List<Widget> c) => Padding(
      padding: const EdgeInsets.symmetric(vertical: 7),
      child: Row(mainAxisAlignment: MainAxisAlignment.center, children: c),
    );
    return Column(
      children: [
        row([key('1'), key('2'), key('3')]),
        row([key('4'), key('5'), key('6')]),
        row([key('7'), key('8'), key('9')]),
        row([
          SizedBox(width: size + 28),
          key('0'),
          _Key(
            size: size,
            onTap: onBackspace,
            transparent: true,
            child: Icon(Icons.backspace_outlined, size: size * 0.34),
          ),
        ]),
      ],
    );
  }
}

class _Key extends StatelessWidget {
  const _Key({
    required this.size,
    required this.onTap,
    required this.child,
    this.transparent = false,
  });
  final double size;
  final VoidCallback onTap;
  final Widget child;
  final bool transparent;

  @override
  Widget build(BuildContext context) {
    return Padding(
      padding: const EdgeInsets.symmetric(horizontal: 14),
      child: Material(
        color: transparent ? Colors.transparent : Palette.surfaceHigh,
        shape: const CircleBorder(),
        clipBehavior: Clip.antiAlias,
        child: InkWell(
          onTap: onTap,
          child: SizedBox(
            width: size,
            height: size,
            child: Center(child: child),
          ),
        ),
      ),
    );
  }
}
