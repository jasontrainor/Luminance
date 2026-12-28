import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import '../protocol/messages.dart';
import 'app_scope.dart';
import 'theme.dart';

/// Opens the Custom sound editor.
Future<void> openSoundScreen(BuildContext context) =>
    Navigator.of(context)
        .push(MaterialPageRoute<void>(builder: (_) => const SoundScreen()));

/// Starting points: a stage reset, then these values.
const _startingPoints = <(String, IconData, Map<String, double>)>[
  ('Night', Icons.nightlight_round, {}),
  (
    'Gentle',
    Icons.waves_rounded,
    {
      'leveller': 1,
      'threshold-db': -20,
      'ratio': 2,
      'knee-db': 12,
      'attack-ms': 20,
      'release-ms': 400,
    },
  ),
  (
    'Clear voices',
    Icons.record_voice_over_rounded,
    {
      'dialog-db': 6,
      'threshold-db': -20,
      'ratio': 3,
      'attack-ms': 10,
      'release-ms': 250,
      'eq': 1,
      'eq-125': -2,
      'eq-2k': 4,
      'eq-4k': 2,
    },
  ),
  (
    'Headphones',
    Icons.headphones_rounded,
    {'threshold-db': -22, 'ratio': 3, 'crossfeed-pct': 45, 'width-pct': 90},
  ),
  ('Flat', Icons.horizontal_rule_rounded, {'compressor': 0}),
];

/// The TV's Custom sound, every stage of it: dialog lift, leveller, compressor
/// (with its curve), a 10-band equalizer, stereo width and crossfeed, and the
/// output. Changes are heard at once; the meters show before and after.
class SoundScreen extends StatefulWidget {
  const SoundScreen({super.key});

  @override
  State<SoundScreen> createState() => _SoundScreenState();
}

class _SoundScreenState extends State<SoundScreen> {
  static const _every = Duration(milliseconds: 300);

  /// Spacing of changes sent while a finger drags, so the TV isn't flooded.
  static const _gap = Duration(milliseconds: 50);

  SoundPage? _page;
  Object? _error;
  Timer? _timer;
  bool _polling = false;
  bool _sending = false;

  /// Values shown here that the TV hasn't confirmed yet.
  final Map<String, double> _local = {};

  /// Values still to send.
  final Map<String, double> _unsent = {};

  /// A reset still to send (a section or `all`), before [_unsent].
  String? _resetUnsent;

  /// Stages shown open; the rest show only their header and state.
  final Set<String> _open = {'Compressor'};

  /// A/B held down.
  bool _holding = false;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _timer ??= Timer.periodic(_every, (_) => _poll());
    if (_page == null && _error == null) _poll();
  }

  @override
  void dispose() {
    _timer?.cancel();
    super.dispose();
  }

  Future<void> _poll() async {
    if (_polling || _sending || _unsent.isNotEmpty || !mounted) return;
    if (_resetUnsent != null) return;
    _polling = true;
    try {
      final page = await context.client.sound();
      if (mounted && !_sending && _unsent.isEmpty) {
        setState(() {
          _page = page;
          _error = null;
        });
      }
    } catch (e) {
      if (mounted) setState(() => _error = e);
    } finally {
      _polling = false;
    }
  }

  void _set(String id, double v) {
    setState(() {
      _local[id] = v;
      _unsent[id] = v;
    });
    _flush();
  }

  Future<void> _flush() async {
    if (_sending || (_unsent.isEmpty && _resetUnsent == null)) return;
    _sending = true;
    final batch = Map.of(_unsent);
    final reset = _resetUnsent;
    _unsent.clear();
    _resetUnsent = null;
    try {
      final page = await context.client.setSound(batch, reset: reset);
      if (!mounted) return;
      setState(() {
        _page = page;
        _error = null;
        batch.forEach((k, v) {
          if (_local[k] == v && !_unsent.containsKey(k)) _local.remove(k);
        });
      });
    } catch (e) {
      if (!mounted) return;
      setState(() => batch.keys.forEach(_local.remove));
      ScaffoldMessenger.of(context)
        ..hideCurrentSnackBar()
        ..showSnackBar(SnackBar(content: Text(_why(e))));
    } finally {
      await Future<void>.delayed(_gap);
      _sending = false;
      if (mounted && (_unsent.isNotEmpty || _resetUnsent != null)) {
        unawaited(_flush());
      }
    }
  }

  String _why(Object e) {
    final s = e.toString();
    if (s.contains('unknown_type')) {
      return 'Update Luminance on the TV to change the sound from here';
    }
    return 'The TV didn\'t take that: $s';
  }

  Future<void> _reset(String section, [Map<String, double> then = const {}]) {
    HapticFeedback.mediumImpact();
    setState(() {
      _local.clear();
      _unsent
        ..clear()
        ..addAll(then);
      _resetUnsent = section;
    });
    return _flush();
  }

  double _value(SoundControl c) => _local[c.id] ?? c.value;

  @override
  Widget build(BuildContext context) {
    final page = _page;
    return Scaffold(
      appBar: AppBar(
        title: const Text('Custom sound'),
        actions: [
          if (page != null)
            IconButton(
              tooltip: 'Reset everything',
              icon: const Icon(Icons.restart_alt_rounded),
              onPressed: () => _reset('all'),
            ),
        ],
      ),
      body: page == null
          ? Center(
              child: _error == null
                  ? const CircularProgressIndicator()
                  : Padding(
                      padding: const EdgeInsets.all(24),
                      child: Text(
                        _why(_error!),
                        textAlign: TextAlign.center,
                        style: const TextStyle(color: Palette.textDim),
                      ),
                    ),
            )
          : _body(context, page),
    );
  }

  Widget _body(BuildContext context, SoundPage page) {
    final sections = <String, List<SoundControl>>{};
    for (final c in page.controls) {
      (sections[c.section] ??= []).add(c);
    }
    return ListView(
      padding: EdgeInsets.fromLTRB(
        16,
        0,
        16,
        40 + MediaQuery.viewPaddingOf(context).bottom,
      ),
      children: [
        if (page.preset != AudioPreset.custom)
          _Banner(
            text: page.playing
                ? 'The TV is using another sound. Any change here switches it '
                      'to Custom.'
                : 'Nothing is playing. Changes are kept for when Custom is '
                      'used.',
            action: page.playing ? 'Use Custom' : null,
            onAction: () => context.client.setAudioPreset(AudioPreset.custom),
          ),
        _profileBar(context, page),
        if (page.meter != null) _MeterCard(meter: page.meter!),
        if (page.playing) _abButton(page),
        const SizedBox(height: 12),
        // Starting points keep the room: speaker levels, delays and output.
        _StartingPoints(onPick: (values) => _reset('sound', values)),
        for (final entry in sections.entries)
          _section(context, page, entry.key, entry.value),
      ],
    );
  }

  Widget _section(
    BuildContext context,
    SoundPage page,
    String name,
    List<SoundControl> controls,
  ) {
    final t = Theme.of(context).textTheme;
    final open = _open.contains(name);
    final summary =
        controls.first.kind == SoundControlKind.slider &&
            controls.first.label != name &&
            !controls.first.display.contains('Off')
        ? '${controls.first.label} ${controls.first.display}'
        : controls.first.display;
    final children = <Widget>[];
    if (name == 'Compressor') {
      children.add(_CurveCard(page: page, value: _value));
    }
    final bands = controls
        .where((c) => c.section == 'Equalizer' && c.id.startsWith('eq-'))
        .toList();
    for (final c in controls) {
      if (bands.contains(c)) continue;
      children.add(_control(c));
    }
    if (bands.isNotEmpty) {
      children.add(
        _EqBands(
          bands: bands,
          value: _value,
          onChanged: _set,
          enabled: bands.first.active,
        ),
      );
    }
    return Padding(
      padding: const EdgeInsets.only(top: 18),
      child: Material(
        color: Palette.surface,
        borderRadius: BorderRadius.circular(20),
        clipBehavior: Clip.antiAlias,
        child: Padding(
          padding: const EdgeInsets.fromLTRB(4, 6, 4, 10),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              Row(
                children: [
                  const SizedBox(width: 14),
                  Expanded(
                    child: InkWell(
                      onTap: () => setState(
                        () => open ? _open.remove(name) : _open.add(name),
                      ),
                      child: Padding(
                        padding: const EdgeInsets.symmetric(vertical: 10),
                        child: Row(
                          children: [
                            Text(
                              name.toUpperCase(),
                              style: t.labelMedium?.copyWith(
                                color: Palette.accent,
                                letterSpacing: 1.4,
                                fontWeight: FontWeight.w700,
                              ),
                            ),
                            const SizedBox(width: 10),
                            Expanded(
                              child: Text(
                                open ? '' : summary,
                                overflow: TextOverflow.ellipsis,
                                style: const TextStyle(
                                  color: Palette.textDim,
                                  fontSize: 13,
                                ),
                              ),
                            ),
                            Icon(
                              open
                                  ? Icons.expand_less_rounded
                                  : Icons.expand_more_rounded,
                              color: Palette.textDim,
                            ),
                          ],
                        ),
                      ),
                    ),
                  ),
                  IconButton(
                    tooltip: 'Reset $name',
                    visualDensity: VisualDensity.compact,
                    icon: const Icon(
                      Icons.restart_alt_rounded,
                      size: 20,
                      color: Palette.textDim,
                    ),
                    onPressed: () => _reset(name),
                  ),
                ],
              ),
              if (open) ...children,
            ],
          ),
        ),
      ),
    );
  }

  /// Profile picker, its actions, and the output it's used on.
  Widget _profileBar(BuildContext context, SoundPage page) {
    if (page.profiles.isEmpty) return const SizedBox.shrink();
    return Padding(
      padding: const EdgeInsets.only(top: 8),
      child: Material(
        color: Palette.surface,
        borderRadius: BorderRadius.circular(20),
        clipBehavior: Clip.antiAlias,
        child: Padding(
          padding: const EdgeInsets.fromLTRB(14, 4, 4, 4),
          child: Column(
            children: [
              Row(
                children: [
                  const Icon(
                    Icons.tune_rounded,
                    color: Palette.accent,
                    size: 20,
                  ),
                  const SizedBox(width: 10),
                  Expanded(
                    child: PopupMenuButton<String>(
                      tooltip: 'Switch profile',
                      onSelected: (name) => _profile(profile: name),
                      itemBuilder: (_) => [
                        for (final p in page.profiles)
                          CheckedPopupMenuItem(
                            value: p,
                            checked: p == page.profile,
                            child: Text(p),
                          ),
                      ],
                      child: Row(
                        children: [
                          Flexible(
                            child: Text(
                              page.profile,
                              overflow: TextOverflow.ellipsis,
                              style: const TextStyle(
                                fontSize: 16,
                                fontWeight: FontWeight.w700,
                              ),
                            ),
                          ),
                          const Icon(Icons.arrow_drop_down_rounded),
                        ],
                      ),
                    ),
                  ),
                  PopupMenuButton<String>(
                    tooltip: 'Profile actions',
                    icon: const Icon(Icons.more_vert_rounded),
                    onSelected: (a) => _profileMenu(context, a, page),
                    itemBuilder: (_) => [
                      const PopupMenuItem(
                        value: 'new',
                        child: Text('Save as new profile…'),
                      ),
                      const PopupMenuItem(
                        value: 'rename',
                        child: Text('Rename…'),
                      ),
                      if (page.profiles.length > 1)
                        const PopupMenuItem(
                          value: 'delete',
                          child: Text('Delete profile'),
                        ),
                    ],
                  ),
                ],
              ),
              if (page.output != null)
                SwitchListTile(
                  contentPadding: const EdgeInsets.only(right: 4),
                  dense: true,
                  title: Text('Use on ${page.output}'),
                  subtitle: const Text(
                    'Switches to this profile whenever this output is in use',
                  ),
                  value: page.bound,
                  onChanged: (on) => _profile(action: on ? 'bind' : 'unbind'),
                ),
            ],
          ),
        ),
      ),
    );
  }

  Future<void> _profileMenu(
    BuildContext context,
    String action,
    SoundPage page,
  ) async {
    switch (action) {
      case 'new':
        final name = await _askName(context, 'New profile', '');
        if (name != null) await _profile(action: 'new', name: name);
      case 'rename':
        final name = await _askName(context, 'Rename profile', page.profile);
        if (name != null && name != page.profile) {
          await _profile(action: 'rename', name: name);
        }
      case 'delete':
        await _profile(action: 'delete');
    }
  }

  Future<String?> _askName(BuildContext context, String title, String now) {
    final text = TextEditingController(text: now);
    return showDialog<String>(
      context: context,
      builder: (ctx) => AlertDialog(
        title: Text(title),
        content: TextField(
          controller: text,
          autofocus: true,
          textCapitalization: TextCapitalization.sentences,
          decoration: const InputDecoration(
            hintText: 'Headphones, Late night…',
          ),
          onSubmitted: (v) => Navigator.pop(ctx, v.trim()),
        ),
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(ctx),
            child: const Text('Cancel'),
          ),
          FilledButton(
            onPressed: () => Navigator.pop(ctx, text.text.trim()),
            child: const Text('Save'),
          ),
        ],
      ),
    ).then((v) => (v == null || v.isEmpty) ? null : v);
  }

  /// A profile switch or action; the reply is the page as it is after.
  Future<void> _profile({String? profile, String? action, String? name}) async {
    HapticFeedback.selectionClick();
    try {
      final page = await context.client.setSound(
        const {},
        profile: profile,
        action: action,
        name: name,
      );
      if (!mounted) return;
      setState(() {
        _local.clear();
        _page = page;
      });
    } catch (e) {
      if (!mounted) return;
      ScaffoldMessenger.of(context)
        ..hideCurrentSnackBar()
        ..showSnackBar(SnackBar(content: Text(_why(e))));
    }
  }

  /// A/B: the original plays while the button is held.
  Widget _abButton(SoundPage page) {
    final on = _holding || page.bypass;
    void hold(bool down) {
      if (_holding == down) return;
      setState(() => _holding = down);
      if (down) HapticFeedback.mediumImpact();
      context.client.setSound(const {}, bypass: down).then((p) {
        if (mounted) setState(() => _page = p);
      }, onError: (Object _) {});
    }

    return Padding(
      padding: const EdgeInsets.only(top: 10),
      child: Listener(
        onPointerDown: (_) => hold(true),
        onPointerUp: (_) => hold(false),
        onPointerCancel: (_) => hold(false),
        child: AnimatedContainer(
          duration: const Duration(milliseconds: 120),
          height: 52,
          alignment: Alignment.center,
          decoration: BoxDecoration(
            borderRadius: BorderRadius.circular(16),
            color: on ? Palette.accent : Palette.surfaceHigh,
            border: Border.all(color: Palette.outline),
          ),
          child: Text(
            on ? 'Playing the original…' : 'Hold to hear the original (A/B)',
            style: TextStyle(
              fontWeight: FontWeight.w700,
              color: on ? Palette.bg : null,
            ),
          ),
        ),
      ),
    );
  }

  Widget _control(SoundControl c) {
    final hint = c.hint.isEmpty
        ? null
        : Text(
            c.hint,
            style: const TextStyle(color: Palette.textDim, fontSize: 12.5),
          );
    switch (c.kind) {
      case SoundControlKind.toggle:
        return SwitchListTile(
          title: Text(c.label),
          subtitle: hint,
          value: _value(c) >= 0.5,
          onChanged: (on) {
            HapticFeedback.selectionClick();
            _set(c.id, on ? 1 : 0);
          },
        );
      case SoundControlKind.choice:
        return Padding(
          padding: const EdgeInsets.symmetric(horizontal: 16, vertical: 8),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              if (c.label != c.section) Text(c.label),
              ?hint,
              const SizedBox(height: 8),
              SizedBox(
                width: double.infinity,
                child: SegmentedButton<int>(
                  showSelectedIcon: false,
                  segments: [
                    for (final (i, o) in c.options.indexed)
                      ButtonSegment(value: i, label: Text(o)),
                  ],
                  selected: {_value(c).round()},
                  onSelectionChanged: c.active
                      ? (s) {
                          HapticFeedback.selectionClick();
                          _set(c.id, s.first.toDouble());
                        }
                      : null,
                ),
              ),
            ],
          ),
        );
      case SoundControlKind.slider:
        return _SliderRow(
          control: c,
          value: _value(c),
          display: _local.containsKey(c.id)
              ? formatValue(c, _local[c.id]!)
              : c.display,
          onChanged: (v) => _set(c.id, v),
        );
    }
  }
}

/// A value as the TV writes it, for values not confirmed yet.
String formatValue(SoundControl c, double v) {
  final whole = c.step >= 1 || v == v.roundToDouble();
  var n = whole
      ? v.toStringAsFixed(0)
      : v.toStringAsFixed(c.step >= 0.1 || v >= 10 ? 1 : 2);
  if (c.unit == 'dB' && v > 0 && c.min < 0) n = '+$n';
  n = n.replaceAll('-', '−');
  return switch (c.unit) {
    ':1' => '$n:1',
    '%' => '$n%',
    '' => n,
    final u => '$n $u',
  };
}

double _snap(SoundControl c, double v) {
  final s = (v / c.step).round() * c.step;
  return double.parse(s.clamp(c.min, c.max).toStringAsFixed(3));
}

/// Slider position 0–1 for a value, and back (log scale for times).
double _toPos(SoundControl c, double v) {
  if (c.max <= c.min) return 0;
  if (c.log && c.min > 0) {
    return math.log(v.clamp(c.min, c.max) / c.min) / math.log(c.max / c.min);
  }
  return ((v - c.min) / (c.max - c.min)).clamp(0, 1);
}

double _fromPos(SoundControl c, double p) {
  final v = c.log && c.min > 0
      ? c.min * math.pow(c.max / c.min, p)
      : c.min + p * (c.max - c.min);
  return _snap(c, v.toDouble());
}

class _SliderRow extends StatelessWidget {
  const _SliderRow({
    required this.control,
    required this.value,
    required this.display,
    required this.onChanged,
  });
  final SoundControl control;
  final double value;
  final String display;
  final ValueChanged<double> onChanged;

  @override
  Widget build(BuildContext context) {
    final c = control;
    final dim = !c.active;
    return Opacity(
      opacity: dim ? 0.45 : 1,
      child: Padding(
        padding: const EdgeInsets.fromLTRB(16, 8, 16, 0),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Row(
              children: [
                Expanded(child: Text(c.label)),
                _Nudge(
                  icon: Icons.remove_rounded,
                  tooltip: 'Less',
                  onTap: () => onChanged(_snap(c, value - c.step)),
                ),
                SizedBox(
                  width: 78,
                  child: Text(
                    display,
                    textAlign: TextAlign.center,
                    style: const TextStyle(
                      fontWeight: FontWeight.w700,
                      fontFeatures: [FontFeature.tabularFigures()],
                    ),
                  ),
                ),
                _Nudge(
                  icon: Icons.add_rounded,
                  tooltip: 'More',
                  onTap: () => onChanged(_snap(c, value + c.step)),
                ),
              ],
            ),
            if (c.hint.isNotEmpty)
              Text(
                c.hint,
                style: const TextStyle(color: Palette.textDim, fontSize: 12.5),
              ),
            Slider(
              value: _toPos(c, value),
              onChanged: (p) {
                final v = _fromPos(c, p);
                if (v != value) onChanged(v);
              },
            ),
          ],
        ),
      ),
    );
  }
}

class _Nudge extends StatelessWidget {
  const _Nudge({
    required this.icon,
    required this.tooltip,
    required this.onTap,
  });
  final IconData icon;
  final String tooltip;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) => IconButton(
    tooltip: tooltip,
    visualDensity: VisualDensity.compact,
    onPressed: () {
      HapticFeedback.selectionClick();
      onTap();
    },
    icon: Icon(icon, size: 20),
  );
}

class _Banner extends StatelessWidget {
  const _Banner({required this.text, this.action, required this.onAction});
  final String text;
  final String? action;
  final VoidCallback onAction;

  @override
  Widget build(BuildContext context) => Container(
    margin: const EdgeInsets.only(top: 4, bottom: 4),
    padding: const EdgeInsets.fromLTRB(14, 10, 8, 10),
    decoration: BoxDecoration(
      color: Palette.surfaceHigh,
      borderRadius: BorderRadius.circular(16),
      border: Border.all(color: Palette.outline),
    ),
    child: Row(
      children: [
        const Icon(Icons.info_outline_rounded, color: Palette.warn, size: 20),
        const SizedBox(width: 10),
        Expanded(child: Text(text, style: const TextStyle(fontSize: 13))),
        if (action != null)
          TextButton(onPressed: onAction, child: Text(action!)),
      ],
    ),
  );
}

class _StartingPoints extends StatelessWidget {
  const _StartingPoints({required this.onPick});
  final ValueChanged<Map<String, double>> onPick;

  @override
  Widget build(BuildContext context) => SizedBox(
    height: 40,
    child: ListView(
      scrollDirection: Axis.horizontal,
      children: [
        const Center(
          child: Text(
            'Start from  ',
            style: TextStyle(color: Palette.textDim, fontSize: 13),
          ),
        ),
        for (final (label, icon, values) in _startingPoints)
          Padding(
            padding: const EdgeInsets.only(right: 8),
            child: ActionChip(
              avatar: Icon(icon, size: 18),
              label: Text(label),
              onPressed: () => onPick(values),
            ),
          ),
      ],
    ),
  );
}

// ------------------------------------------------------------- meters

class _MeterCard extends StatelessWidget {
  const _MeterCard({required this.meter});
  final SoundMeter meter;

  static double _bar(double lufs) => ((lufs + 50) / 45).clamp(0, 1);
  static String _lufs(double v) =>
      v <= -70 ? '—' : v.toStringAsFixed(0).replaceAll('-', '−');
  static String _db(double v) =>
      '${v >= 0 ? '+' : '−'}${v.abs().toStringAsFixed(1)} dB';

  @override
  Widget build(BuildContext context) {
    final m = meter;
    final range = switch ((m.rangeIn, m.rangeOut)) {
      (final a?, final b?) =>
        'Range ${a.toStringAsFixed(0)} LU → '
            '${b.toStringAsFixed(0)} LU',
      _ => 'Measuring the range of quiet to loud…',
    };
    return Container(
      margin: const EdgeInsets.only(top: 8),
      padding: const EdgeInsets.fromLTRB(16, 14, 16, 14),
      decoration: BoxDecoration(
        color: Palette.surface,
        borderRadius: BorderRadius.circular(20),
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          _meterRow(
            'Original',
            _bar(m.inMomentary),
            _lufs(m.inMomentary),
            Palette.textDim,
          ),
          const SizedBox(height: 8),
          _meterRow(
            'You hear',
            _bar(m.outMomentary),
            _lufs(m.outMomentary),
            Palette.accent,
          ),
          const SizedBox(height: 10),
          Text(range, style: const TextStyle(fontSize: 13)),
          const SizedBox(height: 2),
          Text(
            'Show levelling ${_db(m.levelDb)} · loudness match ${_db(m.matchDb)}',
            style: const TextStyle(color: Palette.textDim, fontSize: 12.5),
          ),
          if (m.note.isNotEmpty)
            Text(
              m.note,
              style: const TextStyle(color: Palette.textDim, fontSize: 12.5),
            ),
        ],
      ),
    );
  }

  Widget _meterRow(String label, double level, String text, Color color) => Row(
    children: [
      SizedBox(
        width: 70,
        child: Text(label, style: const TextStyle(fontSize: 13)),
      ),
      Expanded(
        child: ClipRRect(
          borderRadius: BorderRadius.circular(6),
          child: Stack(
            children: [
              Container(height: 12, color: Palette.surfaceHighest),
              AnimatedFractionallySizedBox(
                duration: const Duration(milliseconds: 280),
                widthFactor: level,
                child: Container(height: 12, color: color),
              ),
            ],
          ),
        ),
      ),
      SizedBox(
        width: 44,
        child: Text(
          text,
          textAlign: TextAlign.right,
          style: const TextStyle(
            fontWeight: FontWeight.w700,
            fontFeatures: [FontFeature.tabularFigures()],
          ),
        ),
      ),
    ],
  );
}

// ------------------------------------------------------------- curve

/// The compressor's input → output curve, with the original's loudness now.
class _CurveCard extends StatelessWidget {
  const _CurveCard({required this.page, required this.value});
  final SoundPage page;
  final double Function(SoundControl) value;

  double _v(String id, double fallback) {
    final c = page.control(id);
    return c == null ? fallback : value(c);
  }

  @override
  Widget build(BuildContext context) {
    final on = _v('compressor', 1) >= 0.5;
    final keep = _v('keep-loudness', 0) >= 0.5;
    final curve = _Curve(
      on: on,
      threshold: _v('threshold-db', -24),
      ratio: _v('ratio', 4),
      knee: _v('knee-db', 6),
      makeup: keep ? 0 : _v('makeup-db', 0),
      mix: _v('mix-pct', 100) / 100,
      now: page.meter?.inMomentary,
    );
    return Padding(
      padding: const EdgeInsets.fromLTRB(16, 2, 16, 8),
      child: AspectRatio(aspectRatio: 1.7, child: CustomPaint(painter: curve)),
    );
  }
}

class _Curve extends CustomPainter {
  _Curve({
    required this.on,
    required this.threshold,
    required this.ratio,
    required this.knee,
    required this.makeup,
    required this.mix,
    required this.now,
  });
  final bool on;
  final double threshold, ratio, knee, makeup, mix;
  final double? now;

  static const lo = -60.0;

  /// Output level for input [x] dB (soft knee, makeup, blend).
  double out(double x) {
    if (!on) return x;
    final t = threshold, r = ratio, w = knee;
    double y;
    if (2 * (x - t) < -w) {
      y = x;
    } else if (w > 0 && 2 * (x - t).abs() <= w) {
      final d = x - t + w / 2;
      y = x + (1 / r - 1) * d * d / (2 * w);
    } else {
      y = t + (x - t) / r;
    }
    y += makeup;
    final amp = mix * math.pow(10, y / 20) + (1 - mix) * math.pow(10, x / 20);
    return 20 * math.log(amp) / math.ln10;
  }

  @override
  void paint(Canvas canvas, Size size) {
    final hi = math.max(0.0, makeup.ceilToDouble());
    Offset pt(double x, double y) => Offset(
      (x - lo) / -lo * size.width,
      size.height - (y - lo) / (hi - lo) * size.height,
    );
    final grid = Paint()
      ..color = Palette.outline
      ..strokeWidth = 1;
    for (var db = lo; db <= 0; db += 12) {
      canvas.drawLine(pt(db, lo), pt(db, hi), grid);
      canvas.drawLine(pt(lo, db), pt(0, db), grid);
    }
    // As it came in.
    canvas.drawLine(
      pt(lo, lo),
      pt(0, 0),
      Paint()
        ..color = Palette.textDim.withValues(alpha: 0.5)
        ..strokeWidth = 1.5,
    );
    final path = Path();
    for (var i = 0; i <= 120; i++) {
      final x = lo + i * (-lo / 120);
      final p = pt(x, out(x).clamp(lo, hi));
      i == 0 ? path.moveTo(p.dx, p.dy) : path.lineTo(p.dx, p.dy);
    }
    canvas.drawPath(
      path,
      Paint()
        ..shader = Palette.accentGradient.createShader(Offset.zero & size)
        ..style = PaintingStyle.stroke
        ..strokeWidth = 3
        ..strokeCap = StrokeCap.round,
    );
    if (on) {
      final tp = pt(threshold, threshold);
      canvas.drawLine(
        Offset(tp.dx, 0),
        Offset(tp.dx, size.height),
        Paint()
          ..color = Palette.accent.withValues(alpha: 0.35)
          ..strokeWidth = 1,
      );
    }
    final n = now;
    if (n != null && n > lo) {
      canvas.drawCircle(
        pt(n, out(n).clamp(lo, hi)),
        6,
        Paint()..color = Palette.accent2,
      );
    }
    const style = TextStyle(color: Palette.textDim, fontSize: 11);
    final input = TextPainter(
      text: const TextSpan(text: 'input level', style: style),
      textDirection: TextDirection.ltr,
    )..layout();
    input.paint(
      canvas,
      Offset(size.width - input.width - 4, size.height - input.height - 2),
    );
    final output = TextPainter(
      text: const TextSpan(text: 'output', style: style),
      textDirection: TextDirection.ltr,
    )..layout();
    output.paint(canvas, const Offset(4, 2));
  }

  @override
  bool shouldRepaint(_Curve old) =>
      old.on != on ||
      old.threshold != threshold ||
      old.ratio != ratio ||
      old.knee != knee ||
      old.makeup != makeup ||
      old.mix != mix ||
      old.now != now;
}

// ------------------------------------------------------------- equalizer

class _EqBands extends StatelessWidget {
  const _EqBands({
    required this.bands,
    required this.value,
    required this.onChanged,
    required this.enabled,
  });
  final List<SoundControl> bands;
  final double Function(SoundControl) value;
  final void Function(String id, double v) onChanged;
  final bool enabled;

  @override
  Widget build(BuildContext context) {
    return Opacity(
      opacity: enabled ? 1 : 0.45,
      child: Padding(
        padding: const EdgeInsets.fromLTRB(4, 4, 4, 0),
        child: Row(
          children: [
            for (final b in bands)
              Expanded(
                child: Column(
                  children: [
                    Text(
                      formatValue(b, value(b)).replaceAll(' dB', ''),
                      style: const TextStyle(
                        fontSize: 11,
                        fontWeight: FontWeight.w700,
                        fontFeatures: [FontFeature.tabularFigures()],
                      ),
                    ),
                    SizedBox(
                      height: 170,
                      child: RotatedBox(
                        quarterTurns: 3,
                        child: SliderTheme(
                          data: SliderTheme.of(context).copyWith(
                            trackHeight: 4,
                            // Boost and cut read from the thumb, not a fill.
                            activeTrackColor: Palette.surfaceHighest,
                            inactiveTrackColor: Palette.surfaceHighest,
                            thumbShape: const RoundSliderThumbShape(
                              enabledThumbRadius: 8,
                            ),
                            overlayShape: SliderComponentShape.noOverlay,
                          ),
                          child: Slider(
                            value: _toPos(b, value(b)),
                            onChanged: (p) {
                              final v = _fromPos(b, p);
                              if (v != value(b)) onChanged(b.id, v);
                            },
                          ),
                        ),
                      ),
                    ),
                    GestureDetector(
                      onDoubleTap: () => onChanged(b.id, 0),
                      child: Text(
                        b.label.replaceAll(' Hz', '').replaceAll(' kHz', 'k'),
                        style: const TextStyle(
                          fontSize: 11,
                          color: Palette.textDim,
                        ),
                      ),
                    ),
                  ],
                ),
              ),
          ],
        ),
      ),
    );
  }
}
