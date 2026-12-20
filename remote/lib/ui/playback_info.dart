import 'dart:async';

import 'package:material_ui/material_ui.dart';

import '../protocol/messages.dart';
import 'app_scope.dart';
import 'theme.dart';

/// Opens the technical details of what's playing on the TV.
Future<void> openPlaybackInfo(BuildContext context) => Navigator.of(context)
    .push(MaterialPageRoute<void>(builder: (_) => const PlaybackInfoScreen()));

/// How the TV is playing what it's playing: delivery, video, audio, subtitles,
/// display and dropped frames. Asks again every second while open, so nothing
/// has to cover the picture on the TV.
class PlaybackInfoScreen extends StatefulWidget {
  const PlaybackInfoScreen({super.key});

  @override
  State<PlaybackInfoScreen> createState() => _PlaybackInfoScreenState();
}

class _PlaybackInfoScreenState extends State<PlaybackInfoScreen> {
  static const _every = Duration(seconds: 1);
  PlaybackInfo? _info;
  Object? _error;
  Timer? _timer;
  bool _asking = false;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _timer ??= Timer.periodic(_every, (_) => _load());
    if (_info == null && _error == null) _load();
  }

  @override
  void dispose() {
    _timer?.cancel();
    super.dispose();
  }

  Future<void> _load() async {
    if (_asking || !mounted) return;
    _asking = true;
    try {
      final info = await context.client.playbackInfo();
      if (mounted) {
        setState(() {
          _info = info;
          _error = null;
        });
      }
    } catch (e) {
      if (mounted) setState(() => _error = e);
    } finally {
      _asking = false;
    }
  }

  @override
  Widget build(BuildContext context) {
    final info = _info;
    final t = Theme.of(context).textTheme;
    return Scaffold(
      appBar: AppBar(title: const Text('Playback info')),
      body: info == null
          ? Center(
              child: _error == null
                  ? const CircularProgressIndicator()
                  : const Text(
                      'Couldn\'t ask the TV',
                      style: TextStyle(color: Palette.textDim),
                    ),
            )
          : !info.playing
          ? const Center(
              child: Text(
                'Nothing is playing on the TV',
                style: TextStyle(color: Palette.textDim),
              ),
            )
          : ListView(
              padding: const EdgeInsets.fromLTRB(20, 4, 20, 32),
              children: [
                if (info.title.isNotEmpty)
                  Padding(
                    padding: const EdgeInsets.only(bottom: 8),
                    child: Text(
                      info.title,
                      style: t.titleMedium?.copyWith(
                        fontWeight: FontWeight.w700,
                      ),
                    ),
                  ),
                for (final s in info.sections) ...[
                  Padding(
                    padding: const EdgeInsets.only(top: 18, bottom: 6),
                    child: Text(
                      s.title.toUpperCase(),
                      style: t.labelMedium?.copyWith(
                        color: Palette.accent,
                        letterSpacing: 1.4,
                        fontWeight: FontWeight.w700,
                      ),
                    ),
                  ),
                  for (final (label, value) in s.rows)
                    Padding(
                      padding: const EdgeInsets.symmetric(vertical: 3),
                      child: Row(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        children: [
                          SizedBox(
                            width: 130,
                            child: Text(
                              label,
                              style: t.bodyMedium?.copyWith(
                                color: Palette.textDim,
                              ),
                            ),
                          ),
                          Expanded(
                            child: SelectableText(value, style: t.bodyMedium),
                          ),
                        ],
                      ),
                    ),
                ],
              ],
            ),
    );
  }
}
