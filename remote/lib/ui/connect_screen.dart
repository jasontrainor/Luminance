import '../update/update_banner.dart';

import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import '../branding.dart';
import '../connection/endpoint.dart';
import 'app_scope.dart';
import 'theme.dart';

/// Pick a desktop found over mDNS, or type its address.
class ConnectScreen extends StatefulWidget {
  const ConnectScreen({super.key});

  @override
  State<ConnectScreen> createState() => _ConnectScreenState();
}

class _ConnectScreenState extends State<ConnectScreen> {
  late final discovery = context.services.discovery;

  @override
  void initState() {
    super.initState();
    discovery.start();
  }

  @override
  void dispose() {
    discovery.stop();
    super.dispose();
  }

  void _connect(DesktopEndpoint ep) {
    HapticFeedback.selectionClick();
    context.client.connect(ep);
  }

  Future<void> _manual() async {
    final ep = await showDialog<DesktopEndpoint>(
      context: context,
      builder: (_) => const _ManualDialog(),
    );
    if (ep != null && mounted) _connect(ep);
  }

  @override
  Widget build(BuildContext context) {
    return Scaffold(
      body: DecoratedBox(
        decoration: const BoxDecoration(
          gradient: RadialGradient(
            center: Alignment(-0.8, -1.1),
            radius: 1.4,
            colors: [Color(0xFF2A1A0C), Palette.bg],
          ),
        ),
        child: SafeArea(
          child: ListenableBuilder(
            listenable: discovery,
            builder: (context, _) {
              final list = discovery.desktops;
              return CustomScrollView(
                slivers: [
                  SliverPadding(
                    padding: const EdgeInsets.fromLTRB(24, 36, 24, 8),
                    sliver: SliverToBoxAdapter(child: _header(context)),
                  ),
                  const SliverToBoxAdapter(
                    child: UpdateBanner(
                      margin: EdgeInsets.fromLTRB(16, 16, 16, 0),
                    ),
                  ),
                  SliverPadding(
                    padding: const EdgeInsets.fromLTRB(24, 24, 24, 10),
                    sliver: SliverToBoxAdapter(
                      child: Row(
                        children: [
                          Text(
                            'ON THIS NETWORK',
                            style: Theme.of(context).textTheme.labelMedium
                                ?.copyWith(
                                  color: Palette.textDim,
                                  letterSpacing: 1.4,
                                ),
                          ),
                          const SizedBox(width: 12),
                          if (discovery.running)
                            const SizedBox(
                              width: 14,
                              height: 14,
                              child: CircularProgressIndicator(strokeWidth: 2),
                            ),
                          const Spacer(),
                          IconButton(
                            tooltip: 'Scan again',
                            onPressed: discovery.restart,
                            icon: const Icon(Icons.refresh_rounded),
                          ),
                        ],
                      ),
                    ),
                  ),
                  if (list.isEmpty)
                    SliverToBoxAdapter(child: _empty(context))
                  else
                    SliverPadding(
                      padding: const EdgeInsets.symmetric(horizontal: 16),
                      sliver: SliverList.builder(
                        itemCount: list.length,
                        itemBuilder: (_, i) => _DesktopCard(
                          endpoint: list[i],
                          onTap: () => _connect(list[i]),
                        ),
                      ),
                    ),
                  SliverPadding(
                    padding: const EdgeInsets.fromLTRB(24, 20, 24, 32),
                    sliver: SliverToBoxAdapter(
                      child: OutlinedButton.icon(
                        onPressed: _manual,
                        style: OutlinedButton.styleFrom(
                          minimumSize: const Size.fromHeight(56),
                          shape: RoundedRectangleBorder(
                            borderRadius: BorderRadius.circular(18),
                          ),
                          side: const BorderSide(color: Palette.outline),
                        ),
                        icon: const Icon(Icons.keyboard_rounded),
                        label: const Text('Enter address'),
                      ),
                    ),
                  ),
                  if (discovery.error != null)
                    SliverPadding(
                      padding: const EdgeInsets.symmetric(horizontal: 24),
                      sliver: SliverToBoxAdapter(
                        child: Text(
                          discovery.error!,
                          style: const TextStyle(color: Palette.bad),
                        ),
                      ),
                    ),
                ],
              );
            },
          ),
        ),
      ),
    );
  }

  Widget _header(BuildContext context) {
    final t = Theme.of(context).textTheme;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        ShaderMask(
          shaderCallback: (r) => Palette.accentGradient.createShader(r),
          child: Text(
            kAppName,
            style: t.displaySmall?.copyWith(
              fontWeight: FontWeight.w800,
              color: Colors.white,
            ),
          ),
        ),
        const SizedBox(height: 8),
        Text(
          'Choose the TV to control',
          style: t.titleMedium?.copyWith(color: Palette.textDim),
        ),
      ],
    );
  }

  Widget _empty(BuildContext context) {
    return Padding(
      padding: const EdgeInsets.symmetric(horizontal: 24, vertical: 28),
      child: Column(
        children: [
          const Icon(Icons.wifi_find_rounded, size: 56, color: Palette.outline),
          const SizedBox(height: 16),
          Text(
            'Looking for desktops…',
            style: Theme.of(context).textTheme.titleMedium,
          ),
          const SizedBox(height: 6),
          const Text(
            'Make sure $kDesktopAppName is running and this phone is on the '
            'same Wi-Fi. You can also type its address.',
            textAlign: TextAlign.center,
            style: TextStyle(color: Palette.textDim, height: 1.4),
          ),
        ],
      ),
    );
  }
}

class _DesktopCard extends StatelessWidget {
  const _DesktopCard({required this.endpoint, required this.onTap});
  final DesktopEndpoint endpoint;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    return Padding(
      padding: const EdgeInsets.symmetric(vertical: 6),
      child: Material(
        color: Palette.surfaceHigh,
        borderRadius: BorderRadius.circular(22),
        clipBehavior: Clip.antiAlias,
        child: InkWell(
          onTap: onTap,
          child: Padding(
            padding: const EdgeInsets.all(16),
            child: Row(
              children: [
                Container(
                  width: 52,
                  height: 52,
                  decoration: BoxDecoration(
                    gradient: Palette.accentGradient,
                    borderRadius: BorderRadius.circular(16),
                  ),
                  child: const Icon(
                    Icons.tv_rounded,
                    color: Palette.bg,
                    size: 28,
                  ),
                ),
                const SizedBox(width: 16),
                Expanded(
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      Text(
                        endpoint.displayName,
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                        style: const TextStyle(
                          fontSize: 17,
                          fontWeight: FontWeight.w700,
                        ),
                      ),
                      const SizedBox(height: 3),
                      Text(
                        endpoint.displayAddress ?? 'On this network',
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                        style: const TextStyle(color: Palette.textDim),
                      ),
                    ],
                  ),
                ),
                const Icon(Icons.chevron_right_rounded, color: Palette.textDim),
              ],
            ),
          ),
        ),
      ),
    );
  }
}

class _ManualDialog extends StatefulWidget {
  const _ManualDialog();

  @override
  State<_ManualDialog> createState() => _ManualDialogState();
}

class _ManualDialogState extends State<_ManualDialog> {
  final _c = TextEditingController();
  String? _error;

  @override
  void dispose() {
    _c.dispose();
    super.dispose();
  }

  void _submit() {
    final ep = DesktopEndpoint.parse(_c.text);
    if (ep == null) {
      setState(() => _error = 'Use host or host:port');
      return;
    }
    Navigator.pop(context, ep);
  }

  @override
  Widget build(BuildContext context) {
    return AlertDialog(
      backgroundColor: Palette.surfaceHigh,
      title: const Text('Desktop address'),
      content: TextField(
        controller: _c,
        autofocus: true,
        keyboardType: TextInputType.url,
        textInputAction: TextInputAction.go,
        onSubmitted: (_) => _submit(),
        decoration: InputDecoration(
          hintText: '192.168.1.20:$kDefaultPort',
          errorText: _error,
          fillColor: Palette.surfaceHighest,
        ),
      ),
      actions: [
        TextButton(
          onPressed: () => Navigator.pop(context),
          child: const Text('Cancel'),
        ),
        FilledButton(onPressed: _submit, child: const Text('Connect')),
      ],
    );
  }
}
