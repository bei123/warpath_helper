import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:crypto/crypto.dart';

const githubLatestUrl = 'https://api.github.com/repos/bei123/warpath_helper/releases/latest';
const cloudflareLatestUrl = 'https://warpath-quiz-bank.zhibei66.workers.dev/app/latest';
const cloudflareChunkUrl = 'https://warpath-quiz-bank.zhibei66.workers.dev/app/setup';
const preferredUpdateUrl = 'https://relay.2000gallery.art/warpath';

class AppUpdate {
  AppUpdate({
    required this.version,
    required this.notes,
    required this.sha256,
    required this.size,
    required this.downloadUrl,
    this.chunkBase = '',
    this.parts = 0,
  });

  final String version;
  final String notes;
  final String sha256;
  final int size;
  final String downloadUrl;
  final String chunkBase;
  final int parts;
}

class UpdateCheck {
  UpdateCheck({required this.current, this.latest});

  final String current;
  final AppUpdate? latest;

  bool get available => latest != null && compareVersions(latest!.version, current) > 0;
}

int compareVersions(String left, String right) {
  final a = _parts(left);
  final b = _parts(right);
  final n = a.length > b.length ? a.length : b.length;
  for (var i = 0; i < n; i++) {
    final x = i < a.length ? a[i] : 0;
    final y = i < b.length ? b[i] : 0;
    if (x != y) return x.compareTo(y);
  }
  return 0;
}

List<int> _parts(String version) {
  return version
      .split(RegExp(r'[^0-9]+'))
      .where((part) => part.isNotEmpty)
      .map(int.parse)
      .toList();
}

String currentAppVersion() {
  final dir = File(Platform.resolvedExecutable).parent;
  final file = File('${dir.path}\\version.txt');
  if (file.existsSync()) {
    final text = file.readAsStringSync().trim();
    if (text.isNotEmpty) return text;
  }
  return '0.0.0';
}

String currentAppDir() => File(Platform.resolvedExecutable).parent.path;

List<String> localUpdateSources() {
  final urls = <String>[];
  void add(String raw) {
    final text = raw.trim();
    if (text.isEmpty || text.startsWith('#')) return;
    final url = text.endsWith('/') ? text.substring(0, text.length - 1) : text;
    if (url.startsWith('http://') || url.startsWith('https://')) {
      if (!urls.contains(url)) urls.add(url);
    }
  }

  add(preferredUpdateUrl);

  final env = Platform.environment['WARPATH_UPDATE_URL'];
  if (env != null) add(env);

  final file = File('${currentAppDir()}\\update_source.txt');
  if (file.existsSync()) {
    for (final line in file.readAsLinesSync()) {
      add(line);
    }
  }
  return urls;
}

AppUpdate? newerUpdate(AppUpdate? left, AppUpdate? right) {
  if (left == null) return right;
  if (right == null) return left;
  return compareVersions(right.version, left.version) > 0 ? right : left;
}

Future<UpdateCheck> checkAppUpdate() async {
  final current = currentAppVersion();
  final results = await Future.wait<AppUpdate?>([
    _checkLocalSources(),
    _checkGithub(),
    _checkCloudflare(),
  ]);
  AppUpdate? latest;
  for (final item in results) {
    latest = newerUpdate(latest, item);
  }
  return UpdateCheck(current: current, latest: latest);
}

Future<AppUpdate?> _checkLocalSources() async {
  AppUpdate? latest;
  for (final source in localUpdateSources()) {
    latest = newerUpdate(latest, await _checkManifest('$source/latest.json', source));
  }
  return latest;
}

Future<AppUpdate?> _checkGithub() async {
  final client = HttpClient();
  try {
    final request = await client.getUrl(Uri.parse(githubLatestUrl)).timeout(const Duration(seconds: 12));
    request.headers.set(HttpHeaders.userAgentHeader, 'warpath_helper');
    request.headers.set(HttpHeaders.acceptHeader, 'application/vnd.github+json');
    final response = await request.close().timeout(const Duration(seconds: 12));
    if (response.statusCode != 200) return null;
    final row = jsonDecode(await response.transform(utf8.decoder).join().timeout(const Duration(seconds: 15)));
    if (row is! Map) return null;
    final version = '${row['tag_name'] ?? ''}'.trim().replaceFirst(RegExp(r'^v'), '');
    final assets = row['assets'];
    if (version.isEmpty || assets is! List) return null;
    Map? setup;
    for (final asset in assets) {
      if (asset is! Map) continue;
      final name = '${asset['name'] ?? ''}';
      if (name.contains('Setup') && name.endsWith('.exe')) {
        setup = asset;
        break;
      }
    }
    if (setup == null) return null;
    final downloadUrl = '${setup['browser_download_url'] ?? ''}'.trim();
    if (downloadUrl.isEmpty) return null;
    final digest = '${setup['digest'] ?? ''}'.trim().toLowerCase();
    return AppUpdate(
      version: version,
      notes: '${row['body'] ?? row['name'] ?? ''}'.trim(),
      sha256: digest.startsWith('sha256:') ? digest.substring(7) : digest,
      size: setup['size'] is int ? setup['size'] as int : int.tryParse('${setup['size']}') ?? 0,
      downloadUrl: downloadUrl,
    );
  } catch (_) {
    return null;
  } finally {
    client.close(force: true);
  }
}

Future<AppUpdate?> _checkCloudflare() {
  return _checkManifest(cloudflareLatestUrl, '', chunkBase: cloudflareChunkUrl);
}

Future<AppUpdate?> _checkManifest(String latestUrl, String baseUrl, {String chunkBase = ''}) async {
  final client = HttpClient();
  try {
    final request = await client.getUrl(Uri.parse(latestUrl)).timeout(const Duration(seconds: 12));
    request.headers.set(HttpHeaders.userAgentHeader, 'warpath_helper');
    final response = await request.close().timeout(const Duration(seconds: 12));
    if (response.statusCode != 200) return null;
    final row = jsonDecode(await response.transform(utf8.decoder).join().timeout(const Duration(seconds: 15)));
    if (row is! Map) return null;
    final version = '${row['version'] ?? ''}'.trim();
    if (version.isEmpty) return null;
    final downloadUrl = _resolveDownloadUrl(baseUrl, row);
    final parts = row['parts'] is int ? row['parts'] as int : int.tryParse('${row['parts']}') ?? 0;
    final resolvedChunkBase = chunkBase.isNotEmpty
        ? chunkBase
        : (baseUrl.isNotEmpty && parts > 0 ? '$baseUrl/app/setup' : '');
    if (downloadUrl.isEmpty && (parts <= 0 || resolvedChunkBase.isEmpty)) return null;
    return AppUpdate(
      version: version,
      notes: '${row['notes'] ?? ''}'.trim(),
      sha256: '${row['sha256'] ?? ''}'.trim().toLowerCase(),
      size: row['size'] is int ? row['size'] as int : int.tryParse('${row['size']}') ?? 0,
      downloadUrl: downloadUrl,
      chunkBase: resolvedChunkBase,
      parts: parts,
    );
  } catch (_) {
    return null;
  } finally {
    client.close(force: true);
  }
}

String _resolveDownloadUrl(String baseUrl, Map row) {
  final direct = '${row['downloadUrl'] ?? row['url'] ?? ''}'.trim();
  if (direct.startsWith('http://') || direct.startsWith('https://')) return direct;
  final file = '${row['file'] ?? direct}'.trim();
  if (file.isEmpty || baseUrl.isEmpty) return '';
  if (file.startsWith('http://') || file.startsWith('https://')) return file;
  final base = baseUrl.endsWith('/') ? baseUrl : '$baseUrl/';
  return Uri.parse(base).resolve(file).toString();
}

Future<File> downloadAppUpdate(AppUpdate update, void Function(double progress) onProgress) async {
  if (!RegExp(r'^\d+\.\d+\.\d+$').hasMatch(update.version)) {
    throw StateError('更新版本号无效');
  }
  final root = Directory('${Directory.systemTemp.path}\\warpath_helper_update');
  await root.create(recursive: true);
  final dir = await root.createTemp('v${update.version}-');
  final file = File('${dir.path}\\warpath_helper-Setup-${update.version}.exe');
  if (update.downloadUrl.isNotEmpty) {
    await _downloadUrl(update.downloadUrl, file, update.size, onProgress);
  } else {
    await _downloadChunks(update, file, onProgress);
  }
  if (update.size > 0 && file.lengthSync() != update.size) {
    throw StateError('更新包大小不正确');
  }
  if (update.sha256.isNotEmpty) {
    final digest = (await sha256.bind(file.openRead()).single).toString();
    if (digest != update.sha256) {
      throw StateError('更新包校验失败');
    }
  }
  onProgress(1);
  return file;
}

Future<void> _downloadUrl(String url, File file, int size, void Function(double progress) onProgress) async {
  final client = HttpClient();
  final sink = file.openWrite();
  var received = 0;
  try {
    final request = await client.getUrl(Uri.parse(url)).timeout(const Duration(seconds: 30));
    request.headers.set(HttpHeaders.userAgentHeader, 'warpath_helper');
    request.followRedirects = true;
    final response = await request.close().timeout(const Duration(minutes: 5));
    if (response.statusCode != 200) {
      throw StateError('下载更新失败 (${response.statusCode})');
    }
    final total = size > 0 ? size : response.contentLength;
    await for (final chunk in response.timeout(const Duration(seconds: 45))) {
      sink.add(chunk);
      received += chunk.length;
      if (total > 0) {
        onProgress((received / total).clamp(0, 1));
      }
    }
  } finally {
    await sink.close();
    client.close(force: true);
  }
}

Future<void> _downloadChunks(AppUpdate update, File file, void Function(double progress) onProgress) async {
  if (update.chunkBase.isEmpty || update.parts <= 0) {
    throw StateError('更新包地址无效');
  }
  final sink = file.openWrite();
  final client = HttpClient();
  var received = 0;
  try {
    for (var i = 0; i < update.parts; i++) {
      final request = await client.getUrl(Uri.parse('${update.chunkBase}/$i')).timeout(const Duration(seconds: 30));
      request.headers.set(HttpHeaders.userAgentHeader, 'warpath_helper');
      final response = await request.close().timeout(const Duration(minutes: 3));
      if (response.statusCode != 200) {
        throw StateError('下载更新失败 (${response.statusCode})');
      }
      await for (final chunk in response.timeout(const Duration(seconds: 45))) {
        sink.add(chunk);
        received += chunk.length;
        if (update.size > 0) {
          onProgress((received / update.size).clamp(0, 1));
        } else {
          onProgress(((i + 1) / update.parts).clamp(0, 1));
        }
      }
    }
  } finally {
    await sink.close();
    client.close(force: true);
  }
}

String updateApplyScript() {
  return r'''
param(
  [Parameter(Mandatory = $true)][string]$Setup,
  [Parameter(Mandatory = $true)][string]$Dir,
  [Parameter(Mandatory = $true)][string]$Ui,
  [Parameter(Mandatory = $true)][int]$ParentId,
  [Parameter(Mandatory = $true)][string]$Expected
)
$ErrorActionPreference = 'Stop'
$trace = Join-Path $PSScriptRoot 'apply.log'
$log = Join-Path $PSScriptRoot 'setup.log'
$handoff = $false
function Trace($text) {
  Add-Content -LiteralPath $trace -Value "$(Get-Date -Format o) $text" -Encoding UTF8
}
try {
  Trace "Starting $Expected in $Dir"
  if (!(Test-Path -LiteralPath $Setup -PathType Leaf)) { throw "Missing installer: $Setup" }
  if (!(Test-Path -LiteralPath $Ui -PathType Leaf)) { throw "Missing UI: $Ui" }
  $parent = Get-Process -Id $ParentId -ErrorAction Stop
  $ready = Join-Path $PSScriptRoot 'ready'
  [IO.File]::WriteAllText($ready, 'ready')
  if (!$parent.WaitForExit(30000)) { throw 'UI did not exit in time' }
  if (!(Test-Path -LiteralPath (Join-Path $PSScriptRoot 'confirmed'))) { throw 'Handoff cancelled' }
  $handoff = $true
  Trace 'UI exited; launching installer'
  $setupArgs = @('/SILENT', '/SUPPRESSMSGBOXES', ('/DIR="{0}"' -f $Dir),
                 '/NORESTART', '/NOCLOSEAPPLICATIONS', ('/LOG="{0}"' -f $log))
  $proc = Start-Process -FilePath $Setup -ArgumentList $setupArgs -WorkingDirectory $PSScriptRoot -PassThru
  $proc.WaitForExit()
  Trace "Installer exit: $($proc.ExitCode)"
  if ($proc.ExitCode -ne 0) { throw "Setup failed: $($proc.ExitCode)" }
  $actual = [IO.File]::ReadAllText((Join-Path $Dir 'version.txt')).Trim()
  if ($actual -ne $Expected) { throw "Expected $Expected but installed $actual in $Dir" }
  Trace "Verified $actual; restarting"
  Start-Process -FilePath $Ui -WorkingDirectory $Dir
  Remove-Item -LiteralPath $Setup -ErrorAction SilentlyContinue
} catch {
  $message = $_.Exception.Message
  Trace "ERROR: $message"
  [IO.File]::WriteAllText((Join-Path $PSScriptRoot 'error.txt'), $message)
  if ($handoff) {
    Add-Type -AssemblyName System.Windows.Forms
    [void][System.Windows.Forms.MessageBox]::Show("$message`n`n$trace", 'Warpath update failed')
  }
  exit 1
}
''';
}

List<String> updateApplyArgs({
  required String scriptPath,
  required String setupPath,
  required String appDir,
  required String uiPath,
  required int parentId,
  required String expected,
}) {
  return [
    '-NoProfile', '-NonInteractive', '-ExecutionPolicy', 'Bypass',
    '-File', scriptPath, '-Setup', setupPath, '-Dir', appDir, '-Ui', uiPath,
    '-ParentId', '$parentId', '-Expected', expected,
  ];
}

Future<void> launchAppUpdate(File setup, String version) async {
  final appDir = currentAppDir();
  final dir = setup.parent;
  File marker(String name) => File('${dir.path}\\$name');
  final script = marker('apply_update.ps1');
  await script.writeAsString(updateApplyScript(), flush: true);
  await startUpdateWorker(
    directory: dir,
    args: updateApplyArgs(
      scriptPath: script.path,
      setupPath: setup.path,
      appDir: appDir,
      uiPath: Platform.resolvedExecutable,
      parentId: pid,
      expected: version,
    ),
  );
  final timer = Stopwatch()..start();
  while (timer.elapsed < const Duration(seconds: 15)) {
    if (await marker('error.txt').exists()) {
      throw StateError('${await marker('error.txt').readAsString()}（${dir.path}）');
    }
    if (await marker('ready').exists()) {
      await marker('confirmed').writeAsString('ok', flush: true);
      return;
    }
    await Future<void>.delayed(const Duration(milliseconds: 100));
  }
  throw StateError('安装程序未确认启动，助手未退出。可手动运行：${setup.path}');
}

// Windows PowerShell needs valid standard handles even in noninteractive mode.
Future<void> startUpdateWorker({required Directory directory, required List<String> args}) async {
  final system = Platform.environment['SystemRoot'] ?? r'C:\Windows';
  final worker = await Process.start(
    '$system\\System32\\WindowsPowerShell\\v1.0\\powershell.exe',
    args,
    workingDirectory: directory.path,
    mode: ProcessStartMode.normal,
  );
  await worker.stdin.close();
  unawaited(worker.stdout.drain<void>());
  unawaited(worker.stderr.pipe(File('${directory.path}\\powershell.log').openWrite()).then<void>((_) {}));
}
