import 'package:cached_network_image/cached_network_image.dart';
import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import '../connection/remote_client.dart';
import '../protocol/messages.dart';
import 'app_scope.dart';
import 'browse_common.dart';
import 'details_section.dart';
import 'theme.dart';
import 'widgets.dart';

/// A film, show, season or episode, laid out like the TV's item page: the backdrop with
/// the logo or title over it, the facts, Play / Resume and the toggles, the story, then
/// seasons and episodes, cast and links.
class ItemPage extends StatefulWidget {
  const ItemPage({super.key, required this.item});
  final MediaItem item;

  @override
  State<ItemPage> createState() => _ItemPageState();
}

/// What the page shows once loaded. For a season, [show] is its series and [season] the
/// season to open on.
class _Page {
  _Page({required this.show, this.episode, this.seasons, this.season});
  ItemDetails show;

  /// On an episode's page: the episode (and [show] is the episode too).
  ItemDetails? episode;
  final List<MediaItem>? seasons;
  String? season;
}

class _ItemPageState extends State<ItemPage> {
  late final RemoteClient _client = context.client;
  _Page? _page;
  Object? _error;
  bool _busy = false;
  final Map<String, Future<List<MediaItem>>> _episodes = {};
  final _scroll = ScrollController();

  @override
  void initState() {
    super.initState();
    _client.addListener(_onClient);
    _load();
  }

  @override
  void dispose() {
    _client.removeListener(_onClient);
    _scroll.dispose();
    super.dispose();
  }

  void _onClient() {
    if (_client.isConnected && _page == null && !_busy) _load();
  }

  Future<void> _load() async {
    if (!_client.isConnected) return;
    setState(() {
      _busy = true;
      _error = null;
    });
    try {
      var d = await _client.details(widget.item.id);
      String? openSeason;
      if (d.type == 'Season' && d.seriesId != null) {
        openSeason = d.id;
        d = await _client.details(d.seriesId!);
      }
      List<MediaItem>? seasons;
      if (d.type == 'Series') {
        final r = await _client.browse(
          BrowsePath.items,
          parentId: d.id,
          start: 0,
          limit: 200,
        );
        seasons = r.items ?? const [];
        openSeason ??= _seasonOf(d.nextUp, seasons) ?? seasons.firstOrNull?.id;
      } else if (d.type == 'Episode') {
        openSeason = d.seasonId;
      }
      if (!mounted) return;
      setState(() {
        _page = _Page(
          show: d,
          episode: d.type == 'Episode' ? d : null,
          seasons: seasons,
          season: openSeason,
        );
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

  /// The season an episode (from its "S2E3 · …" subtitle) is in.
  static String? _seasonOf(MediaItem? ep, List<MediaItem> seasons) {
    final m = RegExp(r'S(\d+)').firstMatch(ep?.subtitle ?? '');
    final n = int.tryParse(m?.group(1) ?? '');
    if (n == null) return null;
    return seasons.where((s) => s.index == n).firstOrNull?.id;
  }

  Future<List<MediaItem>> _episodesOf(String seasonId) =>
      _episodes[seasonId] ??= _client
          .browse(BrowsePath.items, parentId: seasonId, start: 0, limit: 200)
          .then((r) => r.items ?? const <MediaItem>[])
          .catchError((Object e) {
            _episodes.remove(seasonId);
            throw e;
          });

  Future<void> _mark({bool? played, bool? favorite}) async {
    final p = _page;
    if (p == null) return;
    HapticFeedback.selectionClick();
    try {
      final d = await _client.markItem(
        p.show.id,
        played: played,
        favorite: favorite,
      );
      if (!mounted) return;
      setState(() {
        p.show = d;
        if (p.episode != null) p.episode = d;
        // Watched marks change the episodes' ticks too.
        if (played != null) _episodes.clear();
      });
    } catch (e) {
      if (!mounted) return;
      ScaffoldMessenger.maybeOf(context)
          ?.showSnackBar(SnackBar(content: Text('Couldn\'t change it: $e')));
    }
  }

  @override
  Widget build(BuildContext context) {
    final p = _page;
    return Scaffold(
      backgroundColor: Palette.bg,
      body: p == null
          ? Stack(
              children: [
                if (_error != null && !_busy)
                  ErrorState(error: _error!, onRetry: _load)
                else
                  const Center(
                    child: CircularProgressIndicator(strokeWidth: 2.6),
                  ),
                const SafeArea(
                  child: Padding(
                    padding: EdgeInsets.all(12),
                    child: GlassBackButton(),
                  ),
                ),
              ],
            )
          : _content(context, p),
    );
  }

  Widget _content(BuildContext context, _Page p) {
    final d = p.show;
    final width = MediaQuery.sizeOf(context).width;
    final bottom = MediaQuery.viewPaddingOf(context).bottom;
    return Stack(
      children: [
        CustomScrollView(
          controller: _scroll,
          slivers: [
            SliverToBoxAdapter(
              child: _Hero(d: d, item: widget.item, width: width),
            ),
            SliverPadding(
              padding: const EdgeInsets.fromLTRB(20, 4, 20, 0),
              sliver: SliverList.list(
                children: [
                  _Facts(d: d),
                  const SizedBox(height: 16),
                  _Actions(
                    d: d,
                    onPlay: (resume) =>
                        playOnDesktop(context, d.id, resume: resume),
                    onMark: _mark,
                  ),
                  if (d.overview != null) ...[
                    const SizedBox(height: 18),
                    OverviewText(
                      text: d.overview!,
                      lines: d.type == 'Movie' ? 5 : 4,
                    ),
                  ],
                  ..._crewLines(d),
                ],
              ),
            ),
            if (p.seasons != null && p.seasons!.isNotEmpty) ...[
              SliverToBoxAdapter(
                child: _SeasonTabs(
                  seasons: p.seasons!,
                  selected: p.season,
                  onPick: (id) => setState(() => p.season = id),
                ),
              ),
            ],
            if (p.season != null)
              _EpisodeList(
                key: ValueKey(p.season),
                title: p.episode != null ? 'More in this season' : null,
                episodes: _episodesOf(p.season!),
                viewing: p.episode?.id,
              ),
            SliverPadding(
              padding: EdgeInsets.fromLTRB(20, 0, 20, 32 + bottom),
              sliver: SliverList.list(
                children: [
                  if (d.cast.isNotEmpty)
                    CastRow(
                      title: d.type == 'Episode' ? 'In this episode' : 'Cast',
                      people: d.cast,
                    ),
                  if (d.showCast.isNotEmpty)
                    CastRow(title: 'Show cast', people: d.showCast),
                  if (d.links.isNotEmpty) ...[
                    const SizedBox(height: 22),
                    const SectionLabel('Links'),
                    const SizedBox(height: 10),
                    Wrap(
                      spacing: 8,
                      runSpacing: 8,
                      children: [for (final l in d.links) LinkChip(link: l)],
                    ),
                  ],
                ],
              ),
            ),
          ],
        ),
        // Once the picture has scrolled away, a band behind the back button so the text
        // passing under it doesn't show through.
        Positioned(
          left: 0,
          right: 0,
          top: 0,
          child: IgnorePointer(
            child: ListenableBuilder(
              listenable: _scroll,
              builder: (context, _) {
                final off = _scroll.hasClients ? _scroll.offset : 0.0;
                final t = ((off - width * 0.4) / (width * 0.3)).clamp(0.0, 1.0);
                return Opacity(
                  opacity: t,
                  child: Container(
                    height: MediaQuery.paddingOf(context).top + 72,
                    decoration: const BoxDecoration(
                      gradient: LinearGradient(
                        begin: Alignment.topCenter,
                        end: Alignment.bottomCenter,
                        colors: [
                          Palette.bg,
                          Color(0xF2080B12),
                          Color(0x00080B12),
                        ],
                        stops: [0, 0.7, 1],
                      ),
                    ),
                  ),
                );
              },
            ),
          ),
        ),
        // Stays put while the page scrolls.
        const Positioned(
          left: 12,
          top: 0,
          child: SafeArea(
            child: Padding(
              padding: EdgeInsets.only(top: 8),
              child: GlassBackButton(),
            ),
          ),
        ),
      ],
    );
  }

  List<Widget> _crewLines(ItemDetails d) {
    final crew = d.crew;
    return [
      if (d.genres.isNotEmpty) ...[
        const SizedBox(height: 14),
        Text(
          d.genres.take(4).join(' · '),
          style: const TextStyle(color: Palette.textFaint, fontSize: 13),
        ),
      ],
      for (final role in const ['Director', 'Writer', 'Creator'])
        if (crew.any((p) => p.kind == role)) ...[
          const SizedBox(height: 6),
          Text(
            '${crewLabel(role)} ${crew.where((p) => p.kind == role).map((p) => p.name).take(3).join(', ')}',
            style: const TextStyle(color: Palette.textFaint, fontSize: 13),
          ),
        ],
    ];
  }
}

/// The backdrop, with the TV's scrims so the text over it reads, the back button, and the
/// logo (or the title) at its foot.
class _Hero extends StatelessWidget {
  const _Hero({required this.d, required this.item, required this.width});
  final ItemDetails d;
  final MediaItem item;
  final double width;

  @override
  Widget build(BuildContext context) {
    final height = width * 0.78;
    final episode = d.type == 'Episode';
    final backdrop = d.backdropId ?? d.id;
    return SizedBox(
      height: height,
      child: Stack(
        fit: StackFit.expand,
        children: [
          ArtImage(
            itemId: episode && d.backdropId == null ? d.id : backdrop,
            imageType: 'Backdrop',
            fallbackType: 'Primary',
            width: width,
            radius: 0,
          ),
          // Bottom to top: the page's background, fading out by 70 %.
          const DecoratedBox(
            decoration: BoxDecoration(
              gradient: LinearGradient(
                begin: Alignment.bottomCenter,
                end: Alignment.topCenter,
                colors: [Palette.bg, Color(0xD9080B12), Color(0x00080B12)],
                stops: [0, 0.35, 0.7],
              ),
            ),
          ),
          // Top fade, so the back button and status bar read over a bright picture.
          const Align(
            alignment: Alignment.topCenter,
            child: SizedBox(
              height: 110,
              width: double.infinity,
              child: DecoratedBox(
                decoration: BoxDecoration(
                  gradient: LinearGradient(
                    begin: Alignment.topCenter,
                    end: Alignment.bottomCenter,
                    colors: [Color(0xA0080B12), Color(0x00080B12)],
                  ),
                ),
              ),
            ),
          ),
          Positioned(
            left: 20,
            right: 20,
            bottom: 6,
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              mainAxisSize: MainAxisSize.min,
              children: [
                if (episode && d.seriesName != null) ...[
                  _ShowLink(d: d),
                  const SizedBox(height: 4),
                  _Title(text: d.name, size: 26),
                ] else
                  _Logo(
                    id: d.logoId,
                    fallback: _Title(text: d.name, size: 32),
                  ),
              ],
            ),
          ),
        ],
      ),
    );
  }
}

class _Title extends StatelessWidget {
  const _Title({required this.text, required this.size});
  final String text;
  final double size;

  @override
  Widget build(BuildContext context) => Text(
    text,
    maxLines: 3,
    overflow: TextOverflow.ellipsis,
    style: TextStyle(
      fontSize: size,
      height: 1.1,
      fontWeight: FontWeight.w800,
      shadows: const [Shadow(color: Color(0x99000000), blurRadius: 12)],
    ),
  );
}

/// On an episode: the show's logo or name, which opens the show.
class _ShowLink extends StatelessWidget {
  const _ShowLink({required this.d});
  final ItemDetails d;

  @override
  Widget build(BuildContext context) => GestureDetector(
    onTap: d.seriesId == null
        ? null
        : () => openItem(
            context,
            MediaItem(
              id: d.seriesId!,
              name: d.seriesName ?? '',
              type: 'Series',
              hasChildren: true,
            ),
          ),
    child: _Logo(
      id: d.logoId,
      maxHeight: 56,
      fallback: Row(
        mainAxisSize: MainAxisSize.min,
        children: [
          Flexible(
            child: Text(
              d.seriesName!,
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
              style: const TextStyle(
                color: Palette.textDim,
                fontSize: 16,
                fontWeight: FontWeight.w700,
              ),
            ),
          ),
          const Icon(Icons.chevron_right_rounded, color: Palette.textDim),
        ],
      ),
    ),
  );
}

/// The title's logo picture, left-aligned; [fallback] when there isn't one.
class _Logo extends StatelessWidget {
  const _Logo({required this.id, required this.fallback, this.maxHeight = 92});
  final String? id;
  final Widget fallback;
  final double maxHeight;

  @override
  Widget build(BuildContext context) {
    final client = context.client;
    final dpr = MediaQuery.devicePixelRatioOf(context);
    final px = ((280 * dpr / 160).ceil() * 160).clamp(160, 1280);
    final url = id == null
        ? null
        : client.imageUrl(id!, type: 'Logo', width: px);
    if (url == null || !ArtImage.loadImages) return fallback;
    return ConstrainedBox(
      constraints: BoxConstraints(maxWidth: 280, maxHeight: maxHeight),
      child: CachedNetworkImage(
        imageUrl: url,
        cacheKey: client.imageCacheKey(id!, type: 'Logo', width: px),
        fit: BoxFit.contain,
        alignment: Alignment.bottomLeft,
        fadeInDuration: const Duration(milliseconds: 160),
        placeholder: (_, _) => SizedBox(height: maxHeight),
        errorWidget: (_, _, _) => fallback,
      ),
    );
  }
}

/// "2016 · PG-13 · 1 h 56 min · ★ 7.9", the tagline, and for an episode "S1 · E4" first.
class _Facts extends StatelessWidget {
  const _Facts({required this.d});
  final ItemDetails d;

  @override
  Widget build(BuildContext context) {
    final rt = d.runtimeSeconds;
    final parts = <InlineSpan>[];
    void add(InlineSpan s) {
      if (parts.isNotEmpty) parts.add(const TextSpan(text: '  ·  '));
      parts.add(s);
    }

    if (d.type == 'Episode' && d.index != null) {
      add(
        TextSpan(
          text: d.parentIndex != null
              ? 'S${d.parentIndex} · E${d.index}'
              : 'Episode ${d.index}',
        ),
      );
    }
    if (d.type == 'Episode' && d.premiereDate != null) {
      add(TextSpan(text: formatDate(d.premiereDate!)));
    } else if (d.year != null) {
      add(TextSpan(text: '${d.year}'));
    }
    if (d.officialRating != null) add(TextSpan(text: d.officialRating));
    if (rt != null && rt > 0 && d.type != 'Series') {
      add(TextSpan(text: formatRuntime(rt)));
    }
    if (d.communityRating != null) {
      add(
        const WidgetSpan(
          alignment: PlaceholderAlignment.middle,
          child: Icon(Icons.star_rounded, size: 16, color: Palette.accent),
        ),
      );
      parts.add(TextSpan(text: ' ${d.communityRating!.toStringAsFixed(1)}'));
    }
    final p = d.progress ?? 0;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        if (parts.isNotEmpty)
          Text.rich(
            TextSpan(children: parts),
            style: const TextStyle(color: Palette.textDim, fontSize: 14.5),
          ),
        if (p > 0 && p < 1 && rt != null && rt > 0) ...[
          const SizedBox(height: 10),
          Row(
            children: [
              SizedBox(
                width: 120,
                child: ClipRRect(
                  borderRadius: BorderRadius.circular(3),
                  child: Container(
                    height: 5,
                    color: const Color(0x30FFFFFF),
                    alignment: Alignment.centerLeft,
                    child: FractionallySizedBox(
                      widthFactor: p,
                      heightFactor: 1,
                      child: const DecoratedBox(
                        decoration: BoxDecoration(gradient: Palette.progress),
                      ),
                    ),
                  ),
                ),
              ),
              const SizedBox(width: 10),
              Text(
                '${formatRuntime(rt * (1 - p))} left',
                style: const TextStyle(color: Palette.textDim, fontSize: 13),
              ),
            ],
          ),
        ],
        if (d.tagline != null) ...[
          const SizedBox(height: 10),
          Text(
            d.tagline!,
            style: const TextStyle(
              fontStyle: FontStyle.italic,
              color: Palette.textDim,
            ),
          ),
        ],
      ],
    );
  }
}

/// Play / Resume (and From start), then Watched and Favourite.
class _Actions extends StatelessWidget {
  const _Actions({required this.d, required this.onPlay, required this.onMark});
  final ItemDetails d;
  final void Function(bool resume) onPlay;
  final Future<void> Function({bool? played, bool? favorite}) onMark;

  @override
  Widget build(BuildContext context) {
    final series = d.type == 'Series';
    final next = d.nextUp;
    final resumeAt = d.resumeSeconds;
    final String playLabel;
    var canResume = false;
    if (series) {
      final ep = next?.subtitle?.split(' · ').first;
      final going = next?.isResumable ?? false;
      playLabel = ep == null
          ? 'Play'
          : going
          ? 'Resume $ep'
          : 'Play $ep';
    } else if (resumeAt != null && resumeAt > 0 && (d.progress ?? 0) < 1) {
      canResume = true;
      playLabel = 'Resume from ${formatDuration(resumeAt)}';
    } else {
      playLabel = 'Play';
    }
    final played = d.played ?? false;
    final favourite = d.favorite ?? false;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        PillButton(
          icon: Icons.play_arrow_rounded,
          label: playLabel,
          primary: true,
          height: 52,
          expand: true,
          onTap: () => onPlay(series || canResume),
        ),
        const SizedBox(height: 10),
        Row(
          children: [
            if (canResume) ...[
              Expanded(
                child: PillButton(
                  icon: Icons.replay_rounded,
                  label: 'From start',
                  expand: true,
                  onTap: () => onPlay(false),
                ),
              ),
              const SizedBox(width: 10),
            ],
            Expanded(
              child: PillButton(
                icon: played
                    ? Icons.check_circle_rounded
                    : Icons.check_circle_outline_rounded,
                label: 'Watched',
                selected: played,
                expand: true,
                onTap: () => onMark(played: !played),
              ),
            ),
            const SizedBox(width: 10),
            PillButton(
              icon: favourite
                  ? Icons.favorite_rounded
                  : Icons.favorite_border_rounded,
              label: '',
              selected: favourite,
              onTap: () => onMark(favorite: !favourite),
            ),
          ],
        ),
      ],
    );
  }
}

/// The seasons as pill tabs, as on the TV.
class _SeasonTabs extends StatelessWidget {
  const _SeasonTabs({
    required this.seasons,
    required this.selected,
    required this.onPick,
  });
  final List<MediaItem> seasons;
  final String? selected;
  final ValueChanged<String> onPick;

  @override
  Widget build(BuildContext context) {
    return Padding(
      padding: const EdgeInsets.only(top: 26, bottom: 6),
      child: SizedBox(
        height: 42,
        child: ListView.separated(
          scrollDirection: Axis.horizontal,
          padding: const EdgeInsets.symmetric(horizontal: 20),
          itemCount: seasons.length,
          separatorBuilder: (_, _) => const SizedBox(width: 8),
          itemBuilder: (context, i) {
            final s = seasons[i];
            final on = s.id == selected;
            return Material(
              color: on ? Colors.white : const Color(0x14FFFFFF),
              borderRadius: BorderRadius.circular(21),
              clipBehavior: Clip.antiAlias,
              child: InkWell(
                onTap: () {
                  HapticFeedback.selectionClick();
                  onPick(s.id);
                },
                child: Padding(
                  padding: const EdgeInsets.symmetric(horizontal: 18),
                  child: Center(
                    child: Row(
                      mainAxisSize: MainAxisSize.min,
                      children: [
                        Text(
                          s.name,
                          style: TextStyle(
                            color: on ? Palette.bg : Palette.textDim,
                            fontWeight: on ? FontWeight.w700 : FontWeight.w500,
                          ),
                        ),
                        if (s.played == true) ...[
                          const SizedBox(width: 6),
                          Icon(
                            Icons.check_rounded,
                            size: 16,
                            color: on ? Palette.bg : Palette.good,
                          ),
                        ],
                      ],
                    ),
                  ),
                ),
              ),
            );
          },
        ),
      ),
    );
  }
}

/// A season's episodes: still, "4. Title", runtime and the story's first lines.
class _EpisodeList extends StatelessWidget {
  const _EpisodeList({
    super.key,
    required this.episodes,
    this.title,
    this.viewing,
  });
  final Future<List<MediaItem>> episodes;
  final String? title;

  /// The episode whose page this is, marked "Viewing".
  final String? viewing;

  @override
  Widget build(BuildContext context) {
    return FutureBuilder<List<MediaItem>>(
      future: episodes,
      builder: (context, snap) {
        if (snap.hasError) {
          return const SliverToBoxAdapter(
            child: Padding(
              padding: EdgeInsets.all(20),
              child: Text(
                'Couldn\'t load the episodes',
                style: TextStyle(color: Palette.textDim),
              ),
            ),
          );
        }
        final eps = snap.data;
        if (eps == null) {
          return const SliverToBoxAdapter(
            child: Padding(
              padding: EdgeInsets.all(28),
              child: Center(
                child: SizedBox(
                  width: 22,
                  height: 22,
                  child: CircularProgressIndicator(strokeWidth: 2),
                ),
              ),
            ),
          );
        }
        return SliverPadding(
          padding: const EdgeInsets.fromLTRB(20, 8, 20, 0),
          sliver: SliverList.list(
            children: [
              if (title != null) ...[
                const SizedBox(height: 18),
                SectionLabel(title!),
                const SizedBox(height: 4),
              ],
              for (final e in eps) _EpisodeRow(ep: e, viewing: e.id == viewing),
            ],
          ),
        );
      },
    );
  }
}

class _EpisodeRow extends StatelessWidget {
  const _EpisodeRow({required this.ep, required this.viewing});
  final MediaItem ep;
  final bool viewing;

  @override
  Widget build(BuildContext context) {
    final rt = ep.runtimeSeconds;
    final title = ep.index != null ? '${ep.index}. ${ep.name}' : ep.name;
    return InkWell(
      borderRadius: BorderRadius.circular(12),
      onTap: viewing
          ? null
          : () {
              HapticFeedback.selectionClick();
              Navigator.of(context)
                  .push(MaterialPageRoute(builder: (_) => ItemPage(item: ep)));
            },
      child: Padding(
        padding: const EdgeInsets.symmetric(vertical: 8),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Row(
              children: [
                SizedBox(
                  width: 148,
                  child: AspectRatio(
                    aspectRatio: 16 / 9,
                    child: CardArt(item: ep),
                  ),
                ),
                const SizedBox(width: 14),
                Expanded(
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      Text(
                        title,
                        maxLines: 2,
                        overflow: TextOverflow.ellipsis,
                        style: const TextStyle(
                          fontWeight: FontWeight.w700,
                          fontSize: 14.5,
                        ),
                      ),
                      const SizedBox(height: 4),
                      Row(
                        children: [
                          if (rt != null && rt > 0)
                            Text(
                              formatRuntime(rt),
                              style: const TextStyle(
                                color: Palette.textFaint,
                                fontSize: 12.5,
                              ),
                            ),
                          if (viewing) ...[
                            const SizedBox(width: 8),
                            const _ViewingTag(),
                          ],
                        ],
                      ),
                    ],
                  ),
                ),
                IconButton(
                  tooltip: 'Play',
                  icon: const Icon(Icons.play_circle_outline_rounded),
                  color: Palette.textDim,
                  onPressed: () =>
                      playOnDesktop(context, ep.id, resume: ep.isResumable),
                ),
              ],
            ),
            if (ep.overview != null) ...[
              const SizedBox(height: 8),
              Text(
                ep.overview!,
                maxLines: 2,
                overflow: TextOverflow.ellipsis,
                style: const TextStyle(
                  color: Palette.textDim,
                  fontSize: 13,
                  height: 1.35,
                ),
              ),
            ],
          ],
        ),
      ),
    );
  }
}

/// The brand-gradient "Viewing" pill on the episode whose page this is.
class _ViewingTag extends StatelessWidget {
  const _ViewingTag();

  @override
  Widget build(BuildContext context) => Container(
    padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 2),
    decoration: BoxDecoration(
      gradient: Palette.accentGradient,
      borderRadius: BorderRadius.circular(10),
    ),
    child: const Text(
      'Viewing',
      style: TextStyle(
        color: Palette.bg,
        fontSize: 11,
        fontWeight: FontWeight.w800,
      ),
    ),
  );
}
