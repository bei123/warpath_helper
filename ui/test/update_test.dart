import 'dart:convert';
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
  [Parameter(Mandatory = $true)][string]$Ui,
  [int]$ParentId, [string]$Expected
)
Set-Content -LiteralPath $Setup -Value $Dir -Encoding utf8
''');
    const appDir = r'D:\install\战火勋章助手';
    final result = await Process.run(
      'powershell.exe',
      updateApplyArgs(
        scriptPath: script.path,
        parentId: pid,
        expected: '1.3.2',
        setupPath: marker.path,
        appDir: appDir,
        uiPath: '$appDir\\warpath_helper_ui.exe',
      ),
    );
    expect(result.exitCode, 0, reason: '${result.stderr}');
    expect(marker.readAsStringSync().trim(), appDir);
    dir.deleteSync(recursive: true);
  });

  test('updater reports missing installer before requesting exit', () async {
    final dir = await Directory.systemTemp.createTemp('warpath preflight ');
    addTearDown(() => dir.delete(recursive: true));
    final script = File('${dir.path}\\apply_update.ps1');
    await script.writeAsString(updateApplyScript());
    final result = await Process.run('powershell.exe', updateApplyArgs(
      scriptPath: script.path,
      setupPath: '${dir.path}\\missing.exe',
      appDir: dir.path,
      uiPath: Platform.resolvedExecutable,
      parentId: pid,
      expected: '1.3.2',
    ));
    expect(result.exitCode, 1);
    expect(File('${dir.path}\\ready').existsSync(), isFalse);
    expect(File('${dir.path}\\error.txt').readAsStringSync(), contains('Missing installer'));
  });

  test('handoff waits, checks installed version and restarts in the right directory', () async {
    final dir = await Directory.systemTemp.createTemp('warpath 更新 测试 ');
    addTearDown(() => dir.delete(recursive: true));
    final script = File('${dir.path}\\apply_update.ps1');
    final setup = File('${dir.path}\\mock.exe')..writeAsStringSync('not executable');
    final parent = await Process.start('powershell.exe', ['-NoProfile', '-Command', 'Start-Sleep 30']);
    addTearDown(() => parent.kill());
    final code = updateApplyScript().replaceFirst(r"$ErrorActionPreference = 'Stop'", r'''
function Start-Process($FilePath, $ArgumentList, $WorkingDirectory, [switch]$PassThru) {
  if ($PassThru) {
    if ($ArgumentList -notcontains ('/DIR="{0}"' -f $Dir)) { throw 'Wrong /DIR' }
    [IO.File]::WriteAllText((Join-Path $Dir 'version.txt'), '1.3.2')
    $fake = [pscustomobject]@{ExitCode=0}
    $fake | Add-Member ScriptMethod WaitForExit {}
    return $fake
  }
  [IO.File]::WriteAllText((Join-Path $Dir 'restart.txt'), $WorkingDirectory)
}
$ErrorActionPreference = 'Stop'
''').replaceFirst(r'if ($handoff)', r'if ($false)');
    await script.writeAsString(code);
    await startUpdateWorker(
      directory: dir,
      args: updateApplyArgs(
        scriptPath: script.path,
        setupPath: setup.path,
        appDir: dir.path,
        uiPath: Platform.resolvedExecutable,
        parentId: parent.pid,
        expected: '1.3.2',
      ),
    );
    for (var i = 0; i < 100 && !File('${dir.path}\\ready').existsSync(); i++) {
      await Future<void>.delayed(const Duration(milliseconds: 100));
    }
    expect(File('${dir.path}\\ready').existsSync(), isTrue,
        reason: dir.listSync().map((e) => e.path.endsWith('.log') ? latin1.decode(File(e.path).readAsBytesSync()) : e.path).join('\n'));
    expect(File('${dir.path}\\version.txt').existsSync(), isFalse);
    File('${dir.path}\\confirmed').writeAsStringSync('ok');
    parent.kill();
    await parent.exitCode;
    for (var i = 0; i < 100 && setup.existsSync(); i++) {
      await Future<void>.delayed(const Duration(milliseconds: 100));
    }
    expect(setup.existsSync(), isFalse, reason: File('${dir.path}\\apply.log').readAsStringSync());
    await Future<void>.delayed(const Duration(milliseconds: 300));
    expect(File('${dir.path}\\restart.txt').readAsStringSync(), dir.path);
    expect(setup.existsSync(), isFalse);
  });
}
