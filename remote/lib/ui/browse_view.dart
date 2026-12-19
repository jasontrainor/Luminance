import 'dart:async';

import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import '../connection/remote_client.dart';
import '../protocol/messages.dart';
import 'app_scope.dart';
import 'theme.dart';
import 'widgets.dart';

/// Runs [load] once connected; shows a spinner, an error with retry, or
/// [builder]. Retries by itself when the connection comes back.
class _Loader<T> extends StatefulWidget {
  const _Loader({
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
  State<_Loader<T>> createState() => _LoaderState<T>();
}

class _LoaderState<T> extends State<_Loader<T>> {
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
      return _ErrorState(error: _error!, onRetry: _run);
    }
    return widget.loading ??
        const Center(child: CircularProgressIndicator(strokeWidth: 2.6));
  }
}

class _ErrorState extends StatelessWidget {
  const _ErrorState({required this.error, required this.onRetry});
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
      body: _Loader<_HomeData>(
        load: (c) async {
          final r = await Future.wait([
            c.browse(BrowsePath.views),
            c.browse(BrowsePath.home),
          ]);
          return _HomeData(r[0].items ?? const [], r[1].rows ?? const []);
        },
        loading: const _HomeSkeleton(),
        builder: (context, data, reload) => RefreshIndicator(
          onRefresh: reload,
          child: CustomScrollView(
            slivers: [
              SliverPadding(
                padding: const EdgeInsets.fromLTRB(16, 8, 16, 8),
                sliver: SliverToBoxAdapter(child: _SearchField()),
              ),
              if (data.views.isNotEmpty) ...[
                const _RowTitle('Libraries'),
                SliverToBoxAdapter(
                  child: SizedBox(
                    height: 108,
                    child: ListView.separated(
                      padding: const EdgeInsets.symmetric(horizontal: 16),
                      scrollDirection: Axis.horizontal,
                      itemCount: data.views.length,
                      separatorBuilder: (_, _) => const SizedBox(width: 12),
                      itemBuilder: (context, i) =>
                          _LibraryCard(item: data.views[i]),
                    ),
                  ),
                ),
              ],
              for (final row in data.rows)
                if (row.items.isNotEmpty) ...[
                  _RowTitle(row.title),
                  SliverToBoxAdapter(child: _ItemRow(items: row.items)),
                ],
              if (data.views.isEmpty && data.rows.isEmpty)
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

class _LibraryCard extends StatelessWidget {
  const _LibraryCard({required this.item});
  final MediaItem item;

  @override
  Widget build(BuildContext context) {
    return SizedBox(
      width: 176,
      child: _Pressable(
        onTap: () => openItem(context, item),
        child: Stack(
          fit: StackFit.expand,
          children: [
            ArtImage(itemId: item.id, width: 176, radius: 18),
            DecoratedBox(
              decoration: BoxDecoration(
                borderRadius: BorderRadius.circular(18),
                gradient: const LinearGradient(
                  begin: Alignment.topCenter,
                  end: Alignment.bottomCenter,
                  colors: [Colors.transparent, Color(0xCC000000)],
                ),
              ),
            ),
            Positioned(
              left: 12,
              right: 12,
              bottom: 10,
              child: Text(
                item.name,
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: const TextStyle(fontWeight: FontWeight.w700),
              ),
            ),
          ],
        ),
      ),
    );
  }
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

/// Artwork with a progress line, title and subtitle.
class ItemCard extends StatelessWidget {
  const ItemCard({super.key, required this.item, required this.aspect});
  final MediaItem item;
  final double aspect;

  @override
  Widget build(BuildContext context) {
    final p = item.progress;
    return _Pressable(
      onTap: () => openItem(context, item),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          AspectRatio(
            aspectRatio: aspect,
            child: Stack(
              fit: StackFit.expand,
              children: [
                LayoutBuilder(
                  builder: (context, box) =>
                      ArtImage(itemId: item.id, width: box.maxWidth),
                ),
                if (item.played == true)
                  const Positioned(
                    top: 6,
                    right: 6,
                    child: CircleAvatar(
                      radius: 11,
                      backgroundColor: Palette.accent,
                      child: Icon(
                        Icons.check_rounded,
                        size: 15,
                        color: Palette.bg,
                      ),
                    ),
                  ),
                if (p != null && p > 0 && p < 1)
                  Positioned(
                    left: 8,
                    right: 8,
                    bottom: 7,
                    child: ClipRRect(
                      borderRadius: BorderRadius.circular(2),
                      child: LinearProgressIndicator(
                        value: p,
                        minHeight: 4,
                        backgroundColor: Colors.black54,
                      ),
                    ),
                  ),
              ],
            ),
          ),
          const SizedBox(height: 7),
          Text(
            item.name,
            maxLines: 1,
            overflow: TextOverflow.ellipsis,
            style: const TextStyle(fontWeight: FontWeight.w600, fontSize: 13.5),
          ),
          if (_subtitleOf(item) case final s?)
            Text(
              s,
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
              style: const TextStyle(color: Palette.textDim, fontSize: 12),
            ),
        ],
      ),
    );
  }
}

String? _subtitleOf(MediaItem i) =>
    i.subtitle ?? (i.year != null ? '${i.year}' : null);

/// Scales down slightly while pressed.
class _Pressable extends StatefulWidget {
  const _Pressable({required this.onTap, required this.child});
  final VoidCallback onTap;
  final Widget child;

  @override
  State<_Pressable> createState() => _PressableState();
}

class _PressableState extends State<_Pressable> {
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

// ---------------------------------------------------------------- open item

void openItem(BuildContext context, MediaItem item) {
  HapticFeedback.selectionClick();
  if (item.hasChildren) {
    Navigator.of(context)
        .push(MaterialPageRoute(builder: (_) => ItemsPage(parent: item)));
  } else {
    showItemSheet(context, item);
  }
}

// ---------------------------------------------------------------- items grid

/// Children of a library / series / season / folder, loaded in pages.
class ItemsPage extends StatefulWidget {
  const ItemsPage({super.key, required this.parent});
  final MediaItem parent;

  @override
  State<ItemsPage> createState() => _ItemsPageState();
}

class _ItemsPageState extends State<ItemsPage> {
  static const _pageSize = 60;
  late final RemoteClient _client = context.client;
  final List<MediaItem> _items = [];
  int? _total;
  bool _loading = false;
  Object? _error;

  bool get _done => _total != null && _items.length >= _total!;

  @override
  void initState() {
    super.initState();
    _client.addListener(_onClient);
    _more();
  }

  @override
  void dispose() {
    _client.removeListener(_onClient);
    super.dispose();
  }

  void _onClient() {
    if (_client.isConnected && _items.isEmpty && !_loading) _more();
  }

  Future<void> _more() async {
    if (_loading || _done || !_client.isConnected) return;
    setState(() {
      _loading = true;
      _error = null;
    });
    try {
      final r = await _client.browse(
        BrowsePath.items,
        parentId: widget.parent.id,
        start: _items.length,
        limit: _pageSize,
      );
      if (!mounted) return;
      final got = r.items ?? const [];
      setState(() {
        _items.addAll(got);
        _total = r.total ?? (got.length < _pageSize ? _items.length : null);
        _loading = false;
      });
    } catch (e) {
      if (!mounted) return;
      setState(() {
        _error = e;
        _loading = false;
      });
    }
  }

  @override
  Widget build(BuildContext context) {
    return Scaffold(
      backgroundColor: Palette.bg,
      appBar: AppBar(
        title: Text(
          widget.parent.name,
          style: const TextStyle(fontWeight: FontWeight.w800),
        ),
      ),
      body: _body(),
    );
  }

  Widget _body() {
    if (_items.isEmpty) {
      if (_error != null) return _ErrorState(error: _error!, onRetry: _more);
      if (_loading || !_done) {
        return const Center(child: CircularProgressIndicator(strokeWidth: 2.6));
      }
      return const Center(
        child: Text('Empty', style: TextStyle(color: Palette.textDim)),
      );
    }
    final art = artFor(_items.first);
    final wide = art.aspect > 1;
    return NotificationListener<ScrollNotification>(
      onNotification: (n) {
        if (n.metrics.extentAfter < 900) _more();
        return false;
      },
      child: GridView.builder(
        padding: const EdgeInsets.fromLTRB(16, 4, 16, 24),
        gridDelegate: SliverGridDelegateWithMaxCrossAxisExtent(
          maxCrossAxisExtent: wide ? 260 : 150,
          crossAxisSpacing: 12,
          mainAxisSpacing: 16,
          childAspectRatio: wide ? art.aspect * 0.74 : art.aspect * 0.78,
        ),
        itemCount: _items.length + (_done ? 0 : 1),
        itemBuilder: (context, i) {
          if (i >= _items.length) {
            return _error != null
                ? IconButton(onPressed: _more, icon: const Icon(Icons.refresh))
                : const Center(
                    child: SizedBox(
                      width: 22,
                      height: 22,
                      child: CircularProgressIndicator(strokeWidth: 2),
                    ),
                  );
          }
          return ItemCard(item: _items[i], aspect: art.aspect);
        },
      ),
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
          ? _ErrorState(error: _error!, onRetry: () => _search(_c.text))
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
    final meta = [item.type, ?_subtitleOf(item)].join(' · ');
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

// ---------------------------------------------------------------- item sheet

Future<void> showItemSheet(BuildContext context, MediaItem item) {
  return showModalBottomSheet<void>(
    context: context,
    useRootNavigator: true,
    isScrollControlled: true,
    builder: (sheetContext) => _ItemSheet(item: item, client: context.client),
  );
}

class _ItemSheet extends StatelessWidget {
  const _ItemSheet({required this.item, required this.client});
  final MediaItem item;
  final RemoteClient client;

  void _play(BuildContext context, bool resume) {
    HapticFeedback.mediumImpact();
    final ok = client.playItem(item.id, resume: resume);
    final messenger = ScaffoldMessenger.maybeOf(context);
    Navigator.pop(context);
    // On success the Now Playing bar updating is the feedback.
    if (!ok) {
      messenger?.showSnackBar(
        const SnackBar(
          content: Text('Not connected to the desktop'),
          duration: Duration(seconds: 2),
        ),
      );
    }
  }

  @override
  Widget build(BuildContext context) {
    final art = artFor(item);
    final width = MediaQuery.sizeOf(context).width;
    final p = item.progress ?? 0;
    final rt = item.runtimeSeconds;
    final meta = [
      if (item.year != null) '${item.year}',
      if (rt != null && rt > 0) formatRuntime(rt),
      item.type,
    ].join(' · ');
    return SafeArea(
      child: Padding(
        padding: const EdgeInsets.fromLTRB(20, 0, 20, 16),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            if (art.aspect > 1)
              AspectRatio(
                aspectRatio: art.aspect,
                child: ArtImage(
                  itemId: item.id,
                  width: width,
                  radius: 18,
                  label: item.name,
                ),
              )
            else
              Row(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  SizedBox(
                    width: 110,
                    height: 110 / art.aspect,
                    child: ArtImage(
                      itemId: item.id,
                      width: 110,
                      radius: 14,
                      label: item.name,
                    ),
                  ),
                  const SizedBox(width: 16),
                  Expanded(child: _titleBlock(meta)),
                ],
              ),
            if (art.aspect > 1) ...[
              const SizedBox(height: 16),
              _titleBlock(meta),
            ],
            if (p > 0 && p < 1) ...[
              const SizedBox(height: 14),
              ClipRRect(
                borderRadius: BorderRadius.circular(3),
                child: LinearProgressIndicator(
                  value: p,
                  minHeight: 5,
                  backgroundColor: Palette.surfaceHighest,
                ),
              ),
              if (rt != null && rt > 0)
                Padding(
                  padding: const EdgeInsets.only(top: 6),
                  child: Text(
                    '${formatDuration(rt * (1 - p))} left',
                    style: const TextStyle(
                      color: Palette.textDim,
                      fontSize: 12.5,
                    ),
                  ),
                ),
            ],
            const SizedBox(height: 20),
            if (item.isResumable) ...[
              _BigButton(
                icon: Icons.play_arrow_rounded,
                label: rt != null && rt > 0
                    ? 'Resume from ${formatDuration(rt * p)}'
                    : 'Resume',
                primary: true,
                onTap: () => _play(context, true),
              ),
              const SizedBox(height: 10),
              _BigButton(
                icon: Icons.replay_rounded,
                label: 'Play from start',
                onTap: () => _play(context, false),
              ),
            ] else
              _BigButton(
                icon: Icons.play_arrow_rounded,
                label: 'Play on ${client.desktopName}',
                primary: true,
                onTap: () => _play(context, false),
              ),
          ],
        ),
      ),
    );
  }

  Widget _titleBlock(String meta) => Column(
    crossAxisAlignment: CrossAxisAlignment.start,
    children: [
      Text(
        item.name,
        style: const TextStyle(fontSize: 21, fontWeight: FontWeight.w800),
      ),
      if (item.subtitle != null) ...[
        const SizedBox(height: 4),
        Text(
          item.subtitle!,
          style: const TextStyle(color: Palette.textDim, fontSize: 15),
        ),
      ],
      const SizedBox(height: 6),
      Text(meta, style: const TextStyle(color: Palette.textDim, fontSize: 13)),
    ],
  );
}

class _BigButton extends StatelessWidget {
  const _BigButton({
    required this.icon,
    required this.label,
    required this.onTap,
    this.primary = false,
  });
  final IconData icon;
  final String label;
  final VoidCallback onTap;
  final bool primary;

  @override
  Widget build(BuildContext context) {
    return Material(
      color: primary ? null : Palette.surfaceHighest,
      borderRadius: BorderRadius.circular(18),
      clipBehavior: Clip.antiAlias,
      child: Ink(
        decoration: primary
            ? BoxDecoration(
                gradient: Palette.accentGradient,
                borderRadius: BorderRadius.circular(18),
              )
            : null,
        child: InkWell(
          onTap: onTap,
          child: SizedBox(
            height: 58,
            width: double.infinity,
            child: Row(
              mainAxisAlignment: MainAxisAlignment.center,
              children: [
                Icon(
                  icon,
                  color: primary ? Palette.bg : Colors.white,
                  size: 26,
                ),
                const SizedBox(width: 10),
                Flexible(
                  child: Text(
                    label,
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: TextStyle(
                      fontSize: 16,
                      fontWeight: FontWeight.w700,
                      color: primary ? Palette.bg : Colors.white,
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
