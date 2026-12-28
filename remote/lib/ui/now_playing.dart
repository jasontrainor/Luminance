import 'dart:ui';

import 'package:flutter/scheduler.dart';
import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import '../connection/remote_client.dart';
import '../protocol/messages.dart';
import 'app_scope.dart';
import 'details_section.dart';
import 'playback_info.dart';
import 'sound_screen.dart';
import 'tv_settings.dart';
import 'theme.dart';
import 'widgets.dart';

/// Compact bar above the tabs while something plays; tap to expand.
class NowPlayingBar extends StatelessWidget {
  const NowPlayingBar({super.key});

  @override
  Widget build(BuildContext context) {
    final client = context.client;
    return ValueListenableBuilder(
      valueListenable: client.state,
      builder: (context, state, _) {
        final np = state?.nowPlaying;
        return AnimatedSize(
          duration: const Duration(milliseconds: 220),
          curve: Curves.easeOutCubic,
          alignment: Alignment.bottomCenter,
          child: np == null
              ? const SizedBox(width: double.infinity)
              : Padding(
                  padding: const EdgeInsets.fromLTRB(12, 6, 12, 8),
                  child: _MiniPlayer(np: np, client: client),
                ),
        );
      },
    );
  }
}

class _MiniPlayer extends StatelessWidget {
  const _MiniPlayer({required this.np, required this.client});
  final NowPlaying np;
  final RemoteClient client;

  @override
  Widget build(BuildContext context) {
    return Material(
      color: Palette.surfaceHighest,
      borderRadius: BorderRadius.circular(20),
      clipBehavior: Clip.antiAlias,
      child: InkWell(
        onTap: () => openNowPlaying(context),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          children: [
            Padding(
              padding: const EdgeInsets.fromLTRB(10, 10, 6, 8),
              child: Row(
                children: [
                  SizedBox(
                    width: 72,
                    height: 44,
                    child: ArtImage(
                      itemId: np.itemId,
                      imageType: 'Primary',
                      width: 72,
                      radius: 10,
                    ),
                  ),
                  const SizedBox(width: 12),
                  Expanded(
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      children: [
                        Text(
                          np.title,
                          maxLines: 1,
                          overflow: TextOverflow.ellipsis,
                          style: const TextStyle(fontWeight: FontWeight.w700),
                        ),
                        if (np.subtitle != null)
                          Text(
                            np.subtitle!,
                            maxLines: 1,
                            overflow: TextOverflow.ellipsis,
                            style: const TextStyle(
                              color: Palette.textDim,
                              fontSize: 13,
                            ),
                          ),
                      ],
                    ),
                  ),
                  IconButton(
                    iconSize: 34,
                    onPressed: () {
                      HapticFeedback.mediumImpact();
                      client.playPause();
                    },
                    icon: Icon(
                      np.paused
                          ? Icons.play_arrow_rounded
                          : Icons.pause_rounded,
                    ),
                  ),
                ],
              ),
            ),
            SizedBox(
              height: 3,
              child: LivePosition(
                np: np,
                builder: (context, pos) => LinearProgressIndicator(
                  value: np.duration > 0 ? (pos / np.duration).clamp(0, 1) : 0,
                  backgroundColor: Colors.transparent,
                  minHeight: 3,
                ),
              ),
            ),
          ],
        ),
      ),
    );
  }
}

/// Rebuilds every frame while playing, estimating the position between the
/// desktop's (at most once a second) state updates.
class LivePosition extends StatefulWidget {
  const LivePosition({super.key, required this.np, required this.builder});
  final NowPlaying np;
  final Widget Function(BuildContext, double position) builder;

  @override
  State<LivePosition> createState() => _LivePositionState();
}

class _LivePositionState extends State<LivePosition>
    with SingleTickerProviderStateMixin {
  late final Ticker _ticker = createTicker((_) => setState(() {}));
  final Stopwatch _since = Stopwatch()..start();

  @override
  void initState() {
    super.initState();
    _sync();
  }

  @override
  void didUpdateWidget(LivePosition old) {
    super.didUpdateWidget(old);
    if (old.np != widget.np) {
      _since.reset();
      _sync();
    }
  }

  void _sync() {
    if (widget.np.paused) {
      if (_ticker.isActive) _ticker.stop();
    } else if (!_ticker.isActive) {
      _ticker.start();
    }
  }

  @override
  void dispose() {
    _ticker.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final np = widget.np;
    var pos = np.position;
    if (!np.paused) {
      // Cap the estimate at 2 s ahead in case updates stop arriving.
      pos += (_since.elapsedMilliseconds / 1000).clamp(0, 2);
    }
    if (np.duration > 0) pos = pos.clamp(0, np.duration);
    return widget.builder(context, pos);
  }
}

Future<void> openNowPlaying(BuildContext context) {
  return showModalBottomSheet<void>(
    context: context,
    isScrollControlled: true,
    useSafeArea: true,
    showDragHandle: false,
    backgroundColor: Palette.bg,
    builder: (_) =>
        const FractionallySizedBox(heightFactor: 1, child: NowPlayingSheet()),
  );
}

/// Full Now Playing controls.
class NowPlayingSheet extends StatelessWidget {
  const NowPlayingSheet({super.key});

  @override
  Widget build(BuildContext context) {
    final client = context.client;
    return ValueListenableBuilder(
      valueListenable: client.state,
      builder: (context, state, _) {
        final np = state?.nowPlaying;
        if (np == null) {
          return Center(
            child: Column(
              mainAxisSize: MainAxisSize.min,
              children: [
                const Icon(
                  Icons.stop_circle_outlined,
                  size: 48,
                  color: Palette.textDim,
                ),
                const SizedBox(height: 12),
                const Text('Nothing playing'),
                const SizedBox(height: 16),
                TextButton(
                  onPressed: () => Navigator.pop(context),
                  child: const Text('Close'),
                ),
              ],
            ),
          );
        }
        return Stack(
          children: [
            // Blurred, dimmed backdrop.
            Positioned.fill(
              child: ImageFiltered(
                imageFilter: ImageFilter.blur(sigmaX: 40, sigmaY: 40),
                child: Opacity(
                  opacity: 0.55,
                  child: ArtImage(
                    itemId: np.itemId,
                    imageType: 'Backdrop',
                    fallbackType: 'Primary',
                    width: 320,
                    radius: 0,
                  ),
                ),
              ),
            ),
            const Positioned.fill(
              child: DecoratedBox(
                decoration: BoxDecoration(
                  gradient: LinearGradient(
                    begin: Alignment.topCenter,
                    end: Alignment.bottomCenter,
                    colors: [Color(0x880A0C11), Color(0xF00A0C11), Palette.bg],
                    stops: [0, 0.55, 1],
                  ),
                ),
              ),
            ),
            _NowPlayingBody(np: np, client: client),
          ],
        );
      },
    );
  }
}

class _NowPlayingBody extends StatelessWidget {
  const _NowPlayingBody({required this.np, required this.client});
  final NowPlaying np;
  final RemoteClient client;

  @override
  Widget build(BuildContext context) {
    final t = Theme.of(context).textTheme;
    final width = MediaQuery.sizeOf(context).width;
    return ListView(
      // Clear the phone's navigation bar: the sheet is drawn edge to edge behind it.
      padding: EdgeInsets.fromLTRB(
        20,
        8,
        20,
        32 + MediaQuery.viewPaddingOf(context).bottom,
      ),
      children: [
        Row(
          children: [
            IconButton(
              onPressed: () => Navigator.pop(context),
              icon: const Icon(Icons.keyboard_arrow_down_rounded, size: 32),
            ),
            const Spacer(),
            Text(
              'NOW PLAYING',
              style: t.labelMedium?.copyWith(
                color: Palette.textDim,
                letterSpacing: 1.6,
              ),
            ),
            const Spacer(),
            IconButton(
              tooltip: 'Playback info',
              onPressed: () => openPlaybackInfo(context),
              icon: const Icon(Icons.info_outline_rounded),
            ),
          ],
        ),
        const SizedBox(height: 12),
        AspectRatio(
          aspectRatio: 16 / 9,
          child: DecoratedBox(
            decoration: BoxDecoration(
              borderRadius: BorderRadius.circular(22),
              boxShadow: const [
                BoxShadow(
                  color: Colors.black54,
                  blurRadius: 30,
                  offset: Offset(0, 14),
                ),
              ],
            ),
            child: ArtImage(
              itemId: np.itemId,
              imageType: 'Backdrop',
              fallbackType: 'Primary',
              width: width,
              radius: 22,
              label: np.title,
            ),
          ),
        ),
        const SizedBox(height: 22),
        Text(
          np.title,
          style: t.headlineSmall?.copyWith(fontWeight: FontWeight.w800),
        ),
        if (np.subtitle != null) ...[
          const SizedBox(height: 4),
          Text(
            np.subtitle!,
            style: t.titleMedium?.copyWith(color: Palette.textDim),
          ),
        ],
        const SizedBox(height: 18),
        _SeekBar(np: np, client: client),
        const SizedBox(height: 6),
        _Transport(np: np, client: client),
        const SizedBox(height: 26),
        _SectionLabel('Sound'),
        const SizedBox(height: 10),
        _PresetPicker(np: np, client: client),
        const SizedBox(height: 8),
        Row(
          children: [
            Expanded(
              child: Text(
                _presetHelp(np.audioPreset),
                style: const TextStyle(color: Palette.textDim, fontSize: 13),
              ),
            ),
            TextButton.icon(
              onPressed: () => openSoundScreen(context),
              icon: const Icon(Icons.graphic_eq_rounded, size: 18),
              label: const Text('Adjust'),
            ),
          ],
        ),
        const SizedBox(height: 14),
        _VolumeSlider(np: np, client: client),
        const SizedBox(height: 18),
        _SectionLabel('Tracks'),
        const SizedBox(height: 6),
        _TrackTile(
          icon: Icons.audiotrack_rounded,
          title: 'Audio',
          tracks: np.audioTracks,
          allowOff: false,
          onPick: (i) => client.setAudioTrack(i!),
        ),
        _TrackTile(
          icon: Icons.subtitles_rounded,
          title: 'Subtitles',
          tracks: np.subtitleTracks,
          allowOff: true,
          onPick: client.setSubtitleTrack,
        ),
        ListTile(
          contentPadding: EdgeInsets.zero,
          leading: const Icon(Icons.tune_rounded, color: Palette.accent),
          title: const Text('Player settings'),
          subtitle: const Text('Speed, timing, zoom, chapters, quality'),
          trailing: const Icon(Icons.chevron_right_rounded),
          onTap: () => openTvSettings(context, 'player'),
        ),
        DetailsSection(key: ValueKey(np.itemId), itemId: np.itemId),
      ],
    );
  }
}

String _presetHelp(AudioPreset p) => switch (p) {
  AudioPreset.off => 'Original sound, no processing.',
  AudioPreset.normalize =>
    'Evens out loud and quiet scenes so you can leave the volume alone.',
  AudioPreset.night =>
    'Strong compression: quiet dialogue up, explosions down.',
  AudioPreset.custom =>
    'Your own chain: leveller, compressor, equalizer, stereo. Tap Adjust.',
  AudioPreset.dialogBoost =>
    'Lifts the centre (voice) channel and softens effects.',
};

class _SectionLabel extends StatelessWidget {
  const _SectionLabel(this.text);
  final String text;

  @override
  Widget build(BuildContext context) => Text(
    text.toUpperCase(),
    style: Theme.of(context).textTheme.labelMedium
        ?.copyWith(color: Palette.textDim, letterSpacing: 1.4),
  );
}

class _SeekBar extends StatefulWidget {
  const _SeekBar({required this.np, required this.client});
  final NowPlaying np;
  final RemoteClient client;

  @override
  State<_SeekBar> createState() => _SeekBarState();
}

class _SeekBarState extends State<_SeekBar> {
  double? _drag;

  @override
  Widget build(BuildContext context) {
    final np = widget.np;
    final dur = np.duration > 0 ? np.duration : 1.0;
    return LivePosition(
      np: np,
      builder: (context, live) {
        final pos = _drag ?? live;
        return Column(
          children: [
            SliderTheme(
              data: SliderTheme.of(context).copyWith(
                thumbShape: RoundSliderThumbShape(
                  enabledThumbRadius: _drag != null ? 10 : 7,
                ),
              ),
              child: Slider(
                value: pos.clamp(0, dur),
                max: dur,
                onChanged: np.duration > 0
                    ? (v) => setState(() => _drag = v)
                    : null,
                onChangeEnd: (v) {
                  HapticFeedback.selectionClick();
                  widget.client.seekAbsolute(v);
                  setState(() => _drag = null);
                },
              ),
            ),
            Padding(
              padding: const EdgeInsets.symmetric(horizontal: 24),
              child: Row(
                children: [
                  Text(
                    formatDuration(pos),
                    style: const TextStyle(
                      color: Palette.textDim,
                      fontFeatures: [FontFeature.tabularFigures()],
                    ),
                  ),
                  const Spacer(),
                  Text(
                    '-${formatDuration(np.duration - pos)}',
                    style: const TextStyle(
                      color: Palette.textDim,
                      fontFeatures: [FontFeature.tabularFigures()],
                    ),
                  ),
                ],
              ),
            ),
          ],
        );
      },
    );
  }
}

class _Transport extends StatelessWidget {
  const _Transport({required this.np, required this.client});
  final NowPlaying np;
  final RemoteClient client;

  @override
  Widget build(BuildContext context) {
    void seek(double s) {
      HapticFeedback.lightImpact();
      client.seekRelative(s);
    }

    return Column(
      children: [
        Row(
          mainAxisAlignment: MainAxisAlignment.spaceEvenly,
          children: [
            IconButton(
              iconSize: 32,
              tooltip: 'Back 30 s',
              onPressed: () => seek(-30),
              icon: const Icon(Icons.replay_30_rounded),
            ),
            IconButton(
              iconSize: 32,
              tooltip: 'Back 10 s',
              onPressed: () => seek(-10),
              icon: const Icon(Icons.replay_10_rounded),
            ),
            PadButton(
              icon: np.paused ? Icons.play_arrow_rounded : Icons.pause_rounded,
              size: 76,
              highlight: true,
              onTap: () {
                HapticFeedback.mediumImpact();
                client.playPause();
              },
            ),
            IconButton(
              iconSize: 32,
              tooltip: 'Forward 10 s',
              onPressed: () => seek(10),
              icon: const Icon(Icons.forward_10_rounded),
            ),
            IconButton(
              iconSize: 32,
              tooltip: 'Forward 30 s',
              onPressed: () => seek(30),
              icon: const Icon(Icons.forward_30_rounded),
            ),
          ],
        ),
        const SizedBox(height: 6),
        Row(
          mainAxisAlignment: MainAxisAlignment.center,
          children: [
            IconButton(
              tooltip: 'Previous',
              onPressed: () => client.playback(PlaybackAction.previous),
              icon: const Icon(Icons.skip_previous_rounded),
            ),
            const SizedBox(width: 18),
            IconButton(
              tooltip: 'Stop',
              onPressed: () {
                HapticFeedback.mediumImpact();
                client.playback(PlaybackAction.stop);
              },
              icon: const Icon(Icons.stop_rounded),
            ),
            const SizedBox(width: 18),
            IconButton(
              tooltip: 'Next',
              onPressed: () => client.playback(PlaybackAction.next),
              icon: const Icon(Icons.skip_next_rounded),
            ),
          ],
        ),
      ],
    );
  }
}

class _PresetPicker extends StatelessWidget {
  const _PresetPicker({required this.np, required this.client});
  final NowPlaying np;
  final RemoteClient client;

  static const _items = [
    (AudioPreset.off, Icons.graphic_eq_rounded, 'Off'),
    (AudioPreset.normalize, Icons.equalizer_rounded, 'Normalize'),
    (AudioPreset.night, Icons.nightlight_round, 'Night'),
    (AudioPreset.dialogBoost, Icons.record_voice_over_rounded, 'Dialog'),
    (AudioPreset.custom, Icons.tune_rounded, 'Custom'),
  ];

  @override
  Widget build(BuildContext context) {
    return Container(
      padding: const EdgeInsets.all(5),
      decoration: BoxDecoration(
        color: Palette.surfaceHigh,
        borderRadius: BorderRadius.circular(22),
      ),
      child: Row(
        children: [
          for (final (p, icon, label) in _items)
            Expanded(
              child: _PresetChip(
                selected: np.audioPreset == p,
                icon: icon,
                label: label,
                onTap: () {
                  HapticFeedback.selectionClick();
                  client.setAudioPreset(p);
                },
              ),
            ),
        ],
      ),
    );
  }
}

class _PresetChip extends StatelessWidget {
  const _PresetChip({
    required this.selected,
    required this.icon,
    required this.label,
    required this.onTap,
  });
  final bool selected;
  final IconData icon;
  final String label;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    return Semantics(
      selected: selected,
      button: true,
      label: label,
      child: GestureDetector(
        onTap: onTap,
        behavior: HitTestBehavior.opaque,
        child: AnimatedContainer(
          duration: const Duration(milliseconds: 180),
          curve: Curves.easeOut,
          height: 64,
          decoration: BoxDecoration(
            borderRadius: BorderRadius.circular(18),
            gradient: selected ? Palette.accentGradient : null,
          ),
          child: Column(
            mainAxisAlignment: MainAxisAlignment.center,
            children: [
              Icon(
                icon,
                size: 22,
                color: selected ? Palette.bg : Palette.textDim,
              ),
              const SizedBox(height: 4),
              Text(
                label,
                style: TextStyle(
                  fontSize: 12,
                  fontWeight: FontWeight.w700,
                  color: selected ? Palette.bg : Palette.textDim,
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }
}

class _VolumeSlider extends StatefulWidget {
  const _VolumeSlider({required this.np, required this.client});
  final NowPlaying np;
  final RemoteClient client;

  @override
  State<_VolumeSlider> createState() => _VolumeSliderState();
}

class _VolumeSliderState extends State<_VolumeSlider> {
  double? _drag;

  @override
  Widget build(BuildContext context) {
    final np = widget.np;
    final v = _drag ?? np.volume.toDouble();
    return Row(
      children: [
        IconButton(
          onPressed: () {
            HapticFeedback.mediumImpact();
            widget.client.setMuted(!np.muted);
          },
          icon: Icon(
            np.muted ? Icons.volume_off_rounded : Icons.volume_up_rounded,
            color: np.muted ? Palette.bad : Colors.white,
          ),
        ),
        Expanded(
          child: Slider(
            value: v.clamp(0, 100),
            max: 100,
            onChanged: (x) => setState(() => _drag = x),
            onChangeEnd: (x) {
              widget.client.setVolume(x.round());
              setState(() => _drag = null);
            },
          ),
        ),
        SizedBox(
          width: 36,
          child: Text(
            '${v.round()}',
            textAlign: TextAlign.right,
            style: const TextStyle(color: Palette.textDim),
          ),
        ),
      ],
    );
  }
}

class _TrackTile extends StatelessWidget {
  const _TrackTile({
    required this.icon,
    required this.title,
    required this.tracks,
    required this.allowOff,
    required this.onPick,
  });
  final IconData icon;
  final String title;
  final List<Track> tracks;
  final bool allowOff;
  final ValueChanged<int?> onPick;

  @override
  Widget build(BuildContext context) {
    final sel = tracks.where((t) => t.selected).firstOrNull;
    final current = sel?.label ?? (allowOff ? 'Off' : 'Default');
    final enabled = tracks.isNotEmpty;
    return ListTile(
      contentPadding: const EdgeInsets.symmetric(horizontal: 4),
      leading: Icon(icon, color: Palette.accent),
      title: Text(title),
      subtitle: Text(
        enabled ? current : 'None available',
        maxLines: 1,
        overflow: TextOverflow.ellipsis,
      ),
      trailing: enabled ? const Icon(Icons.chevron_right_rounded) : null,
      enabled: enabled,
      onTap: () async {
        final picked = await showModalBottomSheet<(int?,)>(
          context: context,
          isScrollControlled: true,
          builder: (context) => SafeArea(
            child: ConstrainedBox(
              constraints: BoxConstraints(
                maxHeight: MediaQuery.sizeOf(context).height * 0.7,
              ),
              child: ListView(
                shrinkWrap: true,
                children: [
                  Padding(
                    padding: const EdgeInsets.fromLTRB(24, 0, 24, 8),
                    child: Text(
                      title,
                      style: const TextStyle(
                        fontSize: 18,
                        fontWeight: FontWeight.w700,
                      ),
                    ),
                  ),
                  if (allowOff)
                    _TrackOption(
                      label: 'Off',
                      selected: sel == null,
                      onTap: () => Navigator.pop(context, (null,)),
                    ),
                  for (final t in tracks)
                    _TrackOption(
                      label: t.label,
                      selected: t.selected,
                      onTap: () => Navigator.pop(context, (t.index,)),
                    ),
                  const SizedBox(height: 8),
                ],
              ),
            ),
          ),
        );
        if (picked != null) {
          HapticFeedback.selectionClick();
          onPick(picked.$1);
        }
      },
    );
  }
}

class _TrackOption extends StatelessWidget {
  const _TrackOption({
    required this.label,
    required this.selected,
    required this.onTap,
  });
  final String label;
  final bool selected;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    return ListTile(
      contentPadding: const EdgeInsets.symmetric(horizontal: 24),
      title: Text(
        label,
        style: TextStyle(
          fontWeight: selected ? FontWeight.w700 : FontWeight.w400,
          color: selected ? Palette.accent : Colors.white,
        ),
      ),
      trailing: selected
          ? const Icon(Icons.check_rounded, color: Palette.accent)
          : null,
      onTap: onTap,
    );
  }
}
