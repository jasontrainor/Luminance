import 'dart:async';

import 'package:material_ui/material_ui.dart';

import '../protocol/messages.dart';
import 'app_scope.dart';
import 'browse_common.dart';
import 'theme.dart';
import 'widgets.dart';

// ---------------------------------------------------------------- home

class _HomeData {
  _HomeData(this.views, this.rows);
  final List<MediaItem> views;
  final List<BrowseRow> rows;
}

/// Browse tab root: search, libraries, then the desktop's home rows.
class BrowseHome extends StatelessWidget {
  const BrowseHome({super.key});

  @override
  Widget build(BuildContext context) {
    return Scaffold(
      backgroundColor: Palette.bg,
      body: Loader<_HomeData>(
        load: (c) async {
          final r = await Future.wait([
            c.browse(BrowsePath.views),
            c.browse(BrowsePath.home),
          ]);
          return _HomeData(r[0].items ?? const [], r[1].rows ?? const []);
        },
        loading: const _HomeSkeleton(),
        builder: (context, data, reload) {
          final rows = [
            for (final r in data.rows)
              if (r.items.isNotEmpty) r,
          ];
          // The TV's hero: the first thing to carry on with.
          final hero = rows.firstOrNull?.items.first;
          return RefreshIndicator(
            onRefresh: reload,
            child: CustomScrollView(
              slivers: [
                SliverPadding(
                  padding: const EdgeInsets.fromLTRB(16, 8, 16, 0),
                  sliver: SliverToBoxAdapter(child: _SearchField()),
                ),
                if (data.views.isNotEmpty)
                  SliverToBoxAdapter(
                    child: SizedBox(
                      height: 64,
                      child: ListView.separated(
                        padding: const EdgeInsets.fromLTRB(16, 14, 16, 10),
                        scrollDirection: Axis.horizontal,
                        itemCount: data.views.length,
                        separatorBuilder: (_, _) => const SizedBox(width: 8),
                        itemBuilder: (context, i) {
                          final v = data.views[i];
                          return PillButton(
                            icon: _libraryIcon(v.name),
                            label: v.name,
                            height: 40,
                            onTap: () => openItem(context, v),
                          );
                        },
                      ),
                    ),
                  ),
                if (hero != null)
                  SliverPadding(
                    padding: const EdgeInsets.fromLTRB(16, 8, 16, 0),
                    sliver: SliverToBoxAdapter(child: _Hero(item: hero)),
                  ),
                for (final (i, row) in rows.indexed)
                  // The hero's row starts after it.
                  if (i > 0 || row.items.length > 1) ...[
                    _RowTitle(row.title),
                    SliverToBoxAdapter(
                      child: _ItemRow(
                        items: i == 0 ? row.items.sublist(1) : row.items,
                      ),
                    ),
                  ],
                if (data.views.isEmpty && rows.isEmpty)
                  const SliverFillRemaining(
                    hasScrollBody: false,
                    child: Center(
                      child: Text(
                        'Nothing here yet',
                        style: TextStyle(color: Palette.textDim),
                      ),
                    ),
                  ),
                const SliverToBoxAdapter(child: SizedBox(height: 24)),
              ],
            ),
          );
        },
      ),
    );
  }
}

IconData _libraryIcon(String name) {
  final n = name.toLowerCase();
  if (n.contains('movie') || n.contains('film')) return Icons.movie_outlined;
  if (n.contains('show') || n.contains('tv') || n.contains('series')) {
    return Icons.tv_rounded;
  }
  if (n.contains('kid') || n.contains('child') || n.contains('family')) {
    return Icons.child_care_rounded;
  }
  if (n.contains('music')) return Icons.music_note_rounded;
  if (n.contains('collection')) return Icons.collections_bookmark_outlined;
  return Icons.video_library_outlined;
}

/// The first item to carry on with, big: its picture under the TV's scrims, the title, how
/// far along it is, and Resume.
class _Hero extends StatelessWidget {
  const _Hero({required this.item});
  final MediaItem item;

  @override
  Widget build(BuildContext context) {
    final episode = item.type == 'Episode';
    final parts = item.subtitle?.split(' · ') ?? const <String>[];
    final title = episode && parts.isNotEmpty ? parts.first : item.name;
    final meta = episode
        ? [...parts.skip(1), item.name].join(' · ')
        : subtitleOf(item) ?? '';
    final p = item.progress ?? 0;
    final rt = item.runtimeSeconds;
    final width = MediaQuery.sizeOf(context).width - 32;
    return Pressable(
      onTap: () => openItem(context, item),
      child: AspectRatio(
        aspectRatio: 16 / 10,
        child: ClipRRect(
          borderRadius: BorderRadius.circular(16),
          child: Stack(
            fit: StackFit.expand,
            children: [
              ArtImage(
                itemId: item.id,
                imageType: 'Backdrop',
                fallbackType: 'Primary',
                width: width,
                radius: 0,
              ),
              const DecoratedBox(
                decoration: BoxDecoration(
                  gradient: LinearGradient(
                    begin: Alignment.bottomCenter,
                    end: Alignment.topCenter,
                    colors: [
                      Color(0xF2080B12),
                      Color(0x99080B12),
                      Color(0x00080B12),
                    ],
                    stops: [0, 0.4, 0.75],
                  ),
                ),
              ),
              Positioned(
                left: 16,
                right: 16,
                bottom: 14,
                child: Row(
                  crossAxisAlignment: CrossAxisAlignment.end,
                  children: [
                    Expanded(
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        mainAxisSize: MainAxisSize.min,
                        children: [
                          Text(
                            title,
                            maxLines: 2,
                            overflow: TextOverflow.ellipsis,
                            style: const TextStyle(
                              fontSize: 22,
                              height: 1.15,
                              fontWeight: FontWeight.w800,
                            ),
                          ),
                          if (meta.isNotEmpty) ...[
                            const SizedBox(height: 3),
                            Text(
                              meta,
                              maxLines: 1,
                              overflow: TextOverflow.ellipsis,
                              style: const TextStyle(color: Palette.textDim),
                            ),
                          ],
                          if (p > 0 && p < 1) ...[
                            const SizedBox(height: 10),
                            SizedBox(
                              width: 140,
                              child: ClipRRect(
                                borderRadius: BorderRadius.circular(3),
                                child: Container(
                                  height: 4,
                                  color: const Color(0x30FFFFFF),
                                  alignment: Alignment.centerLeft,
                                  child: FractionallySizedBox(
                                    widthFactor: p,
                                    heightFactor: 1,
                                    child: const DecoratedBox(
                                      decoration: BoxDecoration(
                                        gradient: Palette.progress,
                                      ),
                                    ),
                                  ),
                                ),
                              ),
                            ),
                            if (rt != null && rt > 0) ...[
                              const SizedBox(height: 5),
                              Text(
                                '${formatRuntime(rt * (1 - p))} left',
                                style: const TextStyle(
                                  color: Palette.textDim,
                                  fontSize: 12,
                                ),
                              ),
                            ],
                          ],
                        ],
                      ),
                    ),
                    const SizedBox(width: 12),
                    PillButton(
                      icon: Icons.play_arrow_rounded,
                      label: p > 0 && p < 1 ? 'Resume' : 'Play',
                      primary: true,
                      height: 44,
                      onTap: () => playOnDesktop(
                        context,
                        item.id,
                        resume: p > 0 && p < 1,
                      ),
                    ),
                  ],
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }
}

class _SearchField extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    return Material(
      color: Palette.surfaceHigh,
      borderRadius: BorderRadius.circular(18),
      child: InkWell(
        borderRadius: BorderRadius.circular(18),
        onTap: () =>
            Navigator.of(context)
                .push(MaterialPageRoute(builder: (_) => const SearchPage())),
        child: const SizedBox(
          height: 52,
          child: Row(
            children: [
              SizedBox(width: 16),
              Icon(Icons.search_rounded, color: Palette.textDim),
              SizedBox(width: 12),
              Text(
                'Search movies, shows, episodes',
                style: TextStyle(color: Palette.textDim, fontSize: 15),
              ),
            ],
          ),
        ),
      ),
    );
  }
}

class _RowTitle extends StatelessWidget {
  const _RowTitle(this.title);
  final String title;

  @override
  Widget build(BuildContext context) => SliverPadding(
    padding: const EdgeInsets.fromLTRB(20, 22, 20, 10),
    sliver: SliverToBoxAdapter(
      child: Text(
        title,
        style: const TextStyle(fontSize: 18, fontWeight: FontWeight.w800),
      ),
    ),
  );
}

class _ItemRow extends StatelessWidget {
  const _ItemRow({required this.items});
  final List<MediaItem> items;

  @override
  Widget build(BuildContext context) {
    // One size per row, from the first item's kind.
    final art = artFor(items.first);
    final w = art.aspect > 1 ? 220.0 : 124.0;
    final h = w / art.aspect + 46;
    return SizedBox(
      height: h,
      child: ListView.separated(
        padding: const EdgeInsets.symmetric(horizontal: 16),
        scrollDirection: Axis.horizontal,
        itemCount: items.length,
        separatorBuilder: (_, _) => const SizedBox(width: 12),
        itemBuilder: (context, i) => SizedBox(
          width: w,
          child: ItemCard(item: items[i], aspect: art.aspect),
        ),
      ),
    );
  }
}

class _HomeSkeleton extends StatelessWidget {
  const _HomeSkeleton();

  @override
  Widget build(BuildContext context) {
    Widget box(double w, double h) => Container(
      width: w,
      height: h,
      decoration: BoxDecoration(
        color: Palette.surfaceHigh,
        borderRadius: BorderRadius.circular(14),
      ),
    );
    return ListView(
      physics: const NeverScrollableScrollPhysics(),
      padding: const EdgeInsets.all(16),
      children: [
        box(double.infinity, 52),
        for (var r = 0; r < 3; r++) ...[
          const SizedBox(height: 26),
          box(140, 18),
          const SizedBox(height: 12),
          SizedBox(
            height: 124,
            child: Row(
              children: [
                for (var i = 0; i < 3; i++) ...[
                  box(200, 112),
                  const SizedBox(width: 12),
                ],
              ],
            ),
          ),
        ],
      ],
    );
  }
}

// ---------------------------------------------------------------- search

class SearchPage extends StatefulWidget {
  const SearchPage({super.key});

  @override
  State<SearchPage> createState() => _SearchPageState();
}

class _SearchPageState extends State<SearchPage> {
  final _c = TextEditingController();
  Timer? _debounce;
  List<MediaItem>? _results;
  bool _loading = false;
  Object? _error;
  int _seq = 0;

  @override
  void dispose() {
    _debounce?.cancel();
    _c.dispose();
    super.dispose();
  }

  void _changed(String q) {
    _debounce?.cancel();
    _debounce = Timer(const Duration(milliseconds: 320), () => _search(q));
  }

  Future<void> _search(String q) async {
    q = q.trim();
    final seq = ++_seq;
    if (q.isEmpty) {
      setState(() {
        _results = null;
        _loading = false;
      });
      return;
    }
    setState(() {
      _loading = true;
      _error = null;
    });
    try {
      final r = await context.client.browse(
        BrowsePath.items,
        search: q,
        start: 0,
        limit: 60,
      );
      if (!mounted || seq != _seq) return;
      setState(() {
        _results = r.items ?? const [];
        _loading = false;
      });
    } catch (e) {
      if (!mounted || seq != _seq) return;
      setState(() {
        _error = e;
        _loading = false;
      });
    }
  }

  @override
  Widget build(BuildContext context) {
    final res = _results;
    return Scaffold(
      backgroundColor: Palette.bg,
      appBar: AppBar(
        titleSpacing: 0,
        title: Padding(
          padding: const EdgeInsets.only(right: 16),
          child: TextField(
            controller: _c,
            autofocus: true,
            onChanged: _changed,
            onSubmitted: _search,
            textInputAction: TextInputAction.search,
            decoration: InputDecoration(
              hintText: 'Search',
              isDense: true,
              prefixIcon: const Icon(Icons.search_rounded),
              suffixIcon: _loading
                  ? const Padding(
                      padding: EdgeInsets.all(14),
                      child: SizedBox(
                        width: 16,
                        height: 16,
                        child: CircularProgressIndicator(strokeWidth: 2),
                      ),
                    )
                  : null,
            ),
          ),
        ),
      ),
      body: _error != null
          ? ErrorState(error: _error!, onRetry: () => _search(_c.text))
          : res == null
          ? const SizedBox.shrink()
          : res.isEmpty
          ? const Center(
              child: Text(
                'No matches',
                style: TextStyle(color: Palette.textDim),
              ),
            )
          : ListView.builder(
              padding: const EdgeInsets.symmetric(vertical: 8),
              itemCount: res.length,
              itemBuilder: (context, i) => _SearchTile(item: res[i]),
            ),
    );
  }
}

class _SearchTile extends StatelessWidget {
  const _SearchTile({required this.item});
  final MediaItem item;

  @override
  Widget build(BuildContext context) {
    final art = artFor(item);
    final w = art.aspect > 1 ? 96.0 : 48.0;
    final meta = [item.type, ?subtitleOf(item)].join(' · ');
    return ListTile(
      contentPadding: const EdgeInsets.symmetric(horizontal: 16, vertical: 4),
      leading: SizedBox(
        width: w,
        height: w / art.aspect,
        child: ArtImage(itemId: item.id, width: w, radius: 8, label: ''),
      ),
      title: Text(item.name, maxLines: 1, overflow: TextOverflow.ellipsis),
      subtitle: Text(
        meta,
        maxLines: 1,
        overflow: TextOverflow.ellipsis,
        style: const TextStyle(color: Palette.textDim),
      ),
      trailing: item.hasChildren
          ? const Icon(Icons.chevron_right_rounded)
          : const Icon(Icons.play_circle_outline_rounded),
      onTap: () => openItem(context, item),
    );
  }
}
