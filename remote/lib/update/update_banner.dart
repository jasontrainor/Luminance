import 'package:material_ui/material_ui.dart';

import '../branding.dart';
import '../ui/app_scope.dart';
import '../ui/theme.dart';
import 'updater.dart';

/// "Update available" card with Install / Later, download progress and messages.
class UpdateBanner extends StatelessWidget {
  const UpdateBanner({
    super.key,
    this.margin = const EdgeInsets.fromLTRB(16, 8, 16, 4),
  });
  final EdgeInsets margin;

  @override
  Widget build(BuildContext context) {
    final u = context.services.updater;
    return ListenableBuilder(
      listenable: u,
      builder: (context, _) {
        final info = u.available;
        if (info == null || u.dismissed) return const SizedBox.shrink();
        final busy =
            u.phase == UpdatePhase.downloading ||
            u.phase == UpdatePhase.installing;
        final t = Theme.of(context).textTheme;
        return Container(
          margin: margin,
          decoration: BoxDecoration(
            borderRadius: BorderRadius.circular(18),
            gradient: Palette.accentGradient,
          ),
          padding: const EdgeInsets.all(1.5),
          child: Container(
            decoration: BoxDecoration(
              color: Palette.surfaceHigh,
              borderRadius: BorderRadius.circular(16.5),
            ),
            padding: const EdgeInsets.fromLTRB(16, 14, 12, 10),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Row(
                  children: [
                    const Icon(
                      Icons.system_update_rounded,
                      color: Palette.accent,
                    ),
                    const SizedBox(width: 12),
                    Expanded(
                      child: Text(
                        '$kAppName ${info.version} is available',
                        style: t.titleSmall?.copyWith(
                          fontWeight: FontWeight.w700,
                        ),
                      ),
                    ),
                  ],
                ),
                if (u.phase == UpdatePhase.downloading) ...[
                  const SizedBox(height: 12),
                  LinearProgressIndicator(
                    value: u.progress > 0 ? u.progress : null,
                    borderRadius: BorderRadius.circular(4),
                  ),
                ],
                if (u.message != null) ...[
                  const SizedBox(height: 8),
                  Text(
                    u.message!,
                    style: const TextStyle(color: Palette.textDim, height: 1.3),
                  ),
                ],
                const SizedBox(height: 4),
                Row(
                  mainAxisAlignment: MainAxisAlignment.end,
                  children: [
                    TextButton(
                      onPressed: busy ? null : u.dismiss,
                      child: const Text('Later'),
                    ),
                    const SizedBox(width: 4),
                    FilledButton(
                      onPressed: busy ? null : u.install,
                      child: Text(switch (u.phase) {
                        UpdatePhase.downloading => 'Downloading…',
                        UpdatePhase.installing => 'Opening…',
                        _ => 'Install',
                      }),
                    ),
                  ],
                ),
              ],
            ),
          ),
        );
      },
    );
  }
}

/// Settings entry: shows the version, checks for updates, or installs one.
class UpdateTile extends StatelessWidget {
  const UpdateTile({super.key});

  @override
  Widget build(BuildContext context) {
    final u = context.services.updater;
    return ListenableBuilder(
      listenable: u,
      builder: (context, _) {
        final info = u.available;
        final checking = u.phase == UpdatePhase.checking;
        return ListTile(
          leading: checking
              ? const SizedBox(
                  width: 24,
                  height: 24,
                  child: CircularProgressIndicator(strokeWidth: 2),
                )
              : Icon(
                  info != null
                      ? Icons.system_update_rounded
                      : Icons.update_rounded,
                  color: info != null ? Palette.accent : null,
                ),
          title: Text(
            info != null
                ? 'Install update ${info.version}'
                : 'Check for updates',
          ),
          subtitle: Text(u.message ?? 'Version ${u.currentVersion}'),
          onTap: checking
              ? null
              : () {
                  if (info != null) {
                    u.dismissed = false;
                    u.install();
                  } else {
                    u.check(manual: true);
                  }
                },
        );
      },
    );
  }
}
