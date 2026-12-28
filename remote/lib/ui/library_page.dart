import 'dart:math' as math;

import 'package:material_ui/material_ui.dart';

import '../connection/remote_client.dart';
import '../protocol/messages.dart';
import 'alphabet_scroller.dart';
import 'app_scope.dart';
import 'browse_common.dart';
import 'theme.dart';
import 'widgets.dart';

/// A way to sort a library: the desktop's key, a label, and what its usual order and the
/// flipped one are called.
typedef _Sort = ({String key, String label, String usual, String flipped});

const List<_Sort> _sorts = [
  (key: 'name', label: 'Name', usual: 'A to Z', flipped: 'Z to A'),
  (
    key: 'added',
    label: 'Date added',
    usual: 'Newest first',
    flipped: 'Oldest first',
  ),
  (key: 'year', label: 'Year', usual: 'Newest first', flipped: 'Oldest first'),
  (
    key: 'release',
    label: 'Release date',
    usual: 'Newest first',
    flipped: 'Oldest first',
  ),
  (
    key: 'rating',
    label: 'Community rating',
    usual: 'Highest first',
    flipped: 'Lowest first',
  ),
  (
    key: 'played',
    label: 'Date played',
    usual: 'Most recent first',
    flipped: 'Least recent first',
  ),
  (
    key: 'runtime',
    label: 'Runtime',
    usual: 'Shortest first',
    flipped: 'Longest first',
  ),
  (key: 'random', label: 'Random', usual: '', flipped: ''),
];

const List<(String?, String)> _filters = [
  (null, 'All'),
  ('unwatched', 'Unwatched'),
  ('watched', 'Watched'),
  ('resumable', 'In progress'),
  ('favourites', 'Favourites'),
];

/// What the user picked for a library, kept while the app runs.
class _View {
  String sort = 'name';
  bool flip = false;
  String? filter;

  bool get byName => sort == 'name' && !flip;
}

/// A library (or folder, or collection) as a grid of posters, as on the TV: sort and filter
/// pills, and the A–Z scroller down the right edge when it's sorted by name.
class LibraryPage extends StatefulWidget {
  const LibraryPage({super.key, required this.parent});
  final MediaItem parent;

  static final Map<String, _View> _views = {};

  @override
  State<LibraryPage> createState() => _LibraryPageState();
}

class _LibraryPageState extends State<LibraryPage> {
  static const _pageSize = 100;
  static const _hPad = 16.0;
  static const _gap = 12.0;
  static const _rowGap = 18.0;
  static const _top = 4.0;

  late final RemoteClient _client = context.client;
  late final _View _view = LibraryPage._views.putIfAbsent(
    widget.parent.id,
    _View.new,
  );
  final _scroll = ScrollController();
  final Map<int, MediaItem> _items = {};
  final Set<int> _pages = {};
  int? _total;
  List<int>? _starts;
  Object? _error;
  int _gen = 0;
  double? _aspect;

  /// The grid's last layout, for jumping to an item and finding the first on screen.
  int _cols = 3;
  double _rowPitch = 1;

  @override
  void initState() {
    super.initState();
    _client.addListener(_onClient);
    _load(0);
  }

  @override
  void dispose() {
    _client.removeListener(_onClient);
    _scroll.dispose();
    super.dispose();
  }

  void _onClient() {
    if (_client.isConnected && _total == null && _pages.isEmpty) _load(0);
  }

  /// Asks for one page, once. Never calls setState before the answer, so it can be called
  /// while building.
  Future<void> _load(int page) async {
    if (_pages.contains(page) || !_client.isConnected) return;
    _pages.add(page);
    final gen = _gen;
    try {
      final r = await _client.browse(
        BrowsePath.items,
        parentId: widget.parent.id,
        start: page * _pageSize,
        limit: _pageSize,
        sort: _view.sort == 'name' ? null : _view.sort,
        descending: _view.flip ? true : null,
        filter: _view.filter,
        letters: page == 0 && _view.byName ? true : null,
      );
      if (!mounted || gen != _gen) return;
      final got = r.items ?? const [];
      setState(() {
        for (final (i, item) in got.indexed) {
          _items[page * _pageSize + i] = item;
        }
        _total =
            r.total ??
            (got.length < _pageSize ? page * _pageSize + got.length : null);
        if (page == 0) {
          _starts = r.letters == null ? null : letterStarts(r.letters!);
          _aspect ??= got.isEmpty ? null : artFor(got.first).aspect;
        }
        _error = null;
      });
    } catch (e) {
      if (!mounted || gen != _gen) return;
      _pages.remove(page);
      setState(() => _error = e);
    }
  }

  void _reset() {
    setState(() {
      _gen++;
      _items.clear();
      _pages.clear();
      _total = null;
      _starts = null;
      _error = null;
    });
    if (_scroll.hasClients) _scroll.jumpTo(0);
    _load(0);
  }

  Future<void> _pickSort() async {
    final current = _sorts.indexWhere((s) => s.key == _view.sort);
    final i = await showChoiceSheet(
      context,
      title: 'Sort by',
      options: [for (final s in _sorts) s.label],
      selected: current,
    );
    if (i == null || !mounted) return;
    if (i == current) {
      // Random again: a new shuffle.
      if (_sorts[i].usual.isEmpty) return _reset();
      // Picking the same sort again flips its order.
      _view.flip = !_view.flip;
    } else {
      _view.sort = _sorts[i].key;
      _view.flip = false;
    }
    _reset();
  }

  Future<void> _pickFilter() async {
    final current = _filters.indexWhere((f) => f.$1 == _view.filter);
    final i = await showChoiceSheet(
      context,
      title: 'Show',
      options: [for (final f in _filters) f.$2],
      selected: current,
    );
    if (i == null || i == current || !mounted) return;
    _view.filter = _filters[i].$1;
    _reset();
  }

  void _flip() {
    _view.flip = !_view.flip;
    _reset();
  }

  int _first() {
    if (!_scroll.hasClients) return 0;
    final row = ((_scroll.offset - _top) / _rowPitch).floor();
    return math.max(0, row) * _cols;
  }

  void _jumpTo(int index) {
    if (!_scroll.hasClients) return;
    final offset = _top + (index ~/ _cols) * _rowPitch;
    _scroll.jumpTo(math.min(offset, _scroll.position.maxScrollExtent));
  }

  @override
  Widget build(BuildContext context) {
    final sort = _sorts.firstWhere(
      (s) => s.key == _view.sort,
      orElse: () => _sorts.first,
    );
    final filter = _filters.firstWhere((f) => f.$1 == _view.filter);
    final total = _total;
    return Scaffold(
      backgroundColor: Palette.bg,
      appBar: AppBar(
        title: Text(
          widget.parent.name,
          style: const TextStyle(
            color: Colors.white,
            fontWeight: FontWeight.w800,
            fontSize: 24,
          ),
        ),
      ),
      body: Column(
        children: [
          SizedBox(
            height: 52,
            child: ListView(
              scrollDirection: Axis.horizontal,
              padding: const EdgeInsets.fromLTRB(_hPad, 2, _hPad, 10),
              children: [
                Center(
                  child: Text(
                    total == null
                        ? ''
                        : total == 1
                        ? '1 title'
                        : '$total titles',
                    style: const TextStyle(color: Palette.textFaint),
                  ),
                ),
                const SizedBox(width: 12),
                PillButton(
                  icon: Icons.sort_rounded,
                  label: sort.label,
                  height: 40,
                  onTap: _pickSort,
                ),
                if (sort.usual.isNotEmpty) ...[
                  const SizedBox(width: 8),
                  PillButton(
                    icon: _view.flip
                        ? Icons.arrow_upward_rounded
                        : Icons.arrow_downward_rounded,
                    label: _view.flip ? sort.flipped : sort.usual,
                    height: 40,
                    onTap: _flip,
                  ),
                ],
                const SizedBox(width: 8),
                PillButton(
                  icon: Icons.filter_list_rounded,
                  label: filter.$2,
                  height: 40,
                  selected: _view.filter != null,
                  onTap: _pickFilter,
                ),
              ],
            ),
          ),
          Expanded(child: _body(total)),
        ],
      ),
    );
  }

  Widget _body(int? total) {
    if (total == null) {
      if (_error != null) {
        return ErrorState(error: _error!, onRetry: () => _load(0));
      }
      return const Center(child: CircularProgressIndicator(strokeWidth: 2.6));
    }
    if (total == 0) {
      return Center(
        child: Column(
          mainAxisSize: MainAxisSize.min,
          children: [
            Text(
              _view.filter == null ? 'Nothing here yet' : 'Nothing matches',
              style: const TextStyle(color: Palette.textDim),
            ),
            if (_view.filter != null) ...[
              const SizedBox(height: 12),
              TextButton(
                onPressed: () {
                  _view.filter = null;
                  _reset();
                },
                child: const Text('Show everything'),
              ),
            ],
          ],
        ),
      );
    }
    final starts = _starts;
    final rail = _view.byName && AlphabetScroller.worthShowing(starts, total);
    final aspect = _aspect ?? 2 / 3;
    final wide = aspect > 1;
    return LayoutBuilder(
      builder: (context, box) {
        final right = rail ? alphabetWidth + 8 : _hPad;
        final usable = box.maxWidth - _hPad - right;
        _cols = math.max(
          wide ? 2 : 3,
          ((usable + _gap) / ((wide ? 220 : 128) + _gap)).floor(),
        );
        final cardW = (usable - _gap * (_cols - 1)) / _cols;
        // Picture, then the title and subtitle lines.
        final extent = cardW / aspect + 7 + 21 + 18;
        _rowPitch = extent + _rowGap;
        return Stack(
          children: [
            RefreshIndicator(
              onRefresh: () async => _reset(),
              child: GridView.builder(
                controller: _scroll,
                padding: EdgeInsets.fromLTRB(
                  _hPad,
                  _top,
                  right,
                  24 + MediaQuery.viewPaddingOf(context).bottom,
                ),
                gridDelegate: SliverGridDelegateWithFixedCrossAxisCount(
                  crossAxisCount: _cols,
                  crossAxisSpacing: _gap,
                  mainAxisSpacing: _rowGap,
                  mainAxisExtent: extent,
                ),
                itemCount: total,
                itemBuilder: (context, i) {
                  final item = _items[i];
                  if (item == null) {
                    _load(i ~/ _pageSize);
                    return _CardPlaceholder(aspect: aspect);
                  }
                  return ItemCard(item: item, aspect: aspect);
                },
              ),
            ),
            if (rail)
              Positioned.fill(
                child: AlphabetScroller(
                  starts: starts!,
                  total: total,
                  first: _first,
                  scrollTo: _jumpTo,
                  repaint: _scroll,
                ),
              ),
          ],
        );
      },
    );
  }
}

/// A card still on its way: the picture's box and two faint lines.
class _CardPlaceholder extends StatelessWidget {
  const _CardPlaceholder({required this.aspect});
  final double aspect;

  @override
  Widget build(BuildContext context) {
    Widget bar(double w) => Container(
      width: w,
      height: 10,
      decoration: BoxDecoration(
        color: Palette.surfaceHigh,
        borderRadius: BorderRadius.circular(5),
      ),
    );
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        AspectRatio(
          aspectRatio: aspect,
          child: DecoratedBox(
            decoration: BoxDecoration(
              color: Palette.surface,
              borderRadius: BorderRadius.circular(10),
            ),
          ),
        ),
        const SizedBox(height: 11),
        bar(80),
        const SizedBox(height: 8),
        bar(40),
      ],
    );
  }
}
