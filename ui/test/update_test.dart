import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:warpath_helper_ui/update.dart';

void main() {
  test('newerUpdate prefers the higher version', () {
    final older = AppUpdate(
      version: '1.2.1',
      notes: '',
      sha256: '',
      size: 0,
      downloadUrl: 'http://example/old.exe',
    );
    final newer = AppUpdate(
      version: '1.2.2',
      notes: '',
      sha256: '',
      size: 0,
      downloadUrl: 'http://example/new.exe',
    );
    expect(compareVersions('1.2.2', '1.2.1'), greaterThan(0));
    expect(newerUpdate(older, newer)?.version, '1.2.2');
    expect(newerUpdate(newer, older)?.version, '1.2.2');
    expect(newerUpdate(null, older)?.version, '1.2.1');
  });

  test('preferred update source is relay.2000gallery.art', () {
    expect(preferredUpdateUrl, 'https://relay.2000gallery.art/warpath');
    expect(localUpdateSources().first, preferredUpdateUrl);
  });

  test('update script stays ASCII so PowerShell keeps the install path', () {
    final script = updateApplyScript();
    expect(script.codeUnits.every((unit) => unit < 128), isTrue);
    expect(script.contains(r'$Dir'), isTrue);
    expect(script.contains('战火'), isFalse);
  });

  test('PowerShell receives the Chinese install directory', () async {
    final dir = Directory('${Directory.systemTemp.path}\\warpath_update_args_test');
    if (dir.existsSync()) {
      dir.deleteSync(recursive: true);
    }
    dir.createSync(recursive: true);
    final script = File('${dir.path}\\apply_update.ps1');
    final marker = File('${dir.path}\\seen.txt');
    script.writeAsStringSync(r'''
param(
  [Parameter(Mandatory = $true)][string]$Setup,
  [Parameter(Mandatory = $true)][string]$Dir,
  [Parameter(Mandatory = $true)][string]$Ui
)
Set-Content -LiteralPath $Setup -Value $Dir -Encoding utf8
''');
    const appDir = r'D:\install\战火勋章助手';
    final result = await Process.run(
      'powershell.exe',
      updateApplyArgs(
        scriptPath: script.path,
        setupPath: marker.path,
        appDir: appDir,
        uiPath: '$appDir\\warpath_helper_ui.exe',
      ),
    );
    expect(result.exitCode, 0, reason: '${result.stderr}');
    expect(marker.readAsStringSync().trim(), appDir);
    dir.deleteSync(recursive: true);
  });
}
