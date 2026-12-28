import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'device_identity.dart';
import 'update.dart';

class AppLog {
  static final List<String> _lines = <String>[];

  static int _sequence = 0;
  static final _session = '${DateTime.now().microsecondsSinceEpoch}-$pid';

  static void add(String line) {
    final text = line.trimRight();
    if (text.isEmpty) return;
    _sequence++;
    _lines.add('[${DateTime.now().toIso8601String()}] $text');
    if (_lines.length > 2000) {
      _lines.removeRange(0, _lines.length - 2000);
    }
  }

  static String dump() => _lines.join('\n');
}

Timer? _logTimer;
bool _telemetryStarted = false;

bool get _inFlutterTest => Platform.environment.containsKey('FLUTTER_TEST');

Future<void> startTelemetry() async {
  if (_telemetryStarted || _inFlutterTest) return;
  _telemetryStarted = true;
  AppLog.add('助手启动 ${currentAppVersion()}');
  await reportDevice();
  await reportLogs();
  await reportMisses();
  _logTimer?.cancel();
  _logTimer = Timer.periodic(const Duration(seconds: 30), (_) {
    unawaited(reportLogs());
    unawaited(reportMisses());
  });
}

void stopTelemetry() {
  _logTimer?.cancel();
  _logTimer = null;
  _telemetryStarted = false;
}

Future<void> reportDevice() async {
  final sources = localUpdateSources();
  if (sources.isEmpty) return;
  final payload = {
    'deviceId': deviceId(),
    'appVersion': currentAppVersion(),
    'hardware': await collectHardware(),
  };
  for (final source in sources) {
    await _postJson('$source/api/device', payload);
  }
}

final _ack = <String, int>{};
bool _sendingLogs = false;

Future<void> reportLogs() async {
  if (_sendingLogs || AppLog._lines.isEmpty) return;
  _sendingLogs = true;
  try {
    final end = AppLog._sequence;
    final lines = List<String>.of(AppLog._lines);
    final first = end - lines.length;
    for (final source in localUpdateSources()) {
      final start = (_ack[source] ?? first).clamp(first, end).toInt();
      if (start == end) continue;
      final incremental = await _postJson('$source/api/logs', {
        'deviceId': deviceId(),
        'appVersion': currentAppVersion(),
        'text': lines.skip(start - first).join('\n'),
        'session': AppLog._session,
        'sequence': start,
      });
      // Only advance for a server that acknowledges durable history storage.
      if (incremental == true) {
        _ack[source] = end;
      } else if (incremental == false) {
        _ack.remove(source);
      }
    }
  } finally {
    _sendingLogs = false;
  }
}

String deviceId() =>
    resolveDeviceId(currentAppDir(), Platform.environment['LOCALAPPDATA']);

Future<Map<String, dynamic>> collectHardware() async {
  final info = <String, dynamic>{
    'hostname': Platform.localHostname,
    'os': Platform.operatingSystem,
    'osVersion': Platform.operatingSystemVersion,
    'dart': Platform.version,
    'processors': Platform.numberOfProcessors,
    'locale': Platform.localeName,
  };
  if (!Platform.isWindows) return info;
  try {
    final result = await Process.run(
      'powershell.exe',
      [
        '-NoProfile',
        '-ExecutionPolicy',
        'Bypass',
        '-Command',
        r'''
$cs = Get-CimInstance Win32_ComputerSystem
$os = Get-CimInstance Win32_OperatingSystem
$cpu = Get-CimInstance Win32_Processor | Select-Object -First 1
$board = Get-CimInstance Win32_BaseBoard
$bios = Get-CimInstance Win32_BIOS
@{
  hostname = $env:COMPUTERNAME
  user = $env:USERNAME
  manufacturer = $cs.Manufacturer
  model = $cs.Model
  os = $os.Caption
  osVersion = $os.Version
  arch = $os.OSArchitecture
  cpu = $cpu.Name
  cores = $cpu.NumberOfCores
  threads = $cpu.NumberOfLogicalProcessors
  ramBytes = [int64]$cs.TotalPhysicalMemory
  board = $board.Product
  bios = $bios.SMBIOSBIOSVersion
  gpu = @(Get-CimInstance Win32_VideoController | ForEach-Object { $_.Name })
  disks = @(Get-CimInstance Win32_DiskDrive | ForEach-Object { @{ model = $_.Model; size = [int64]$_.Size; serial = ([string]$_.SerialNumber).Trim() } })
  mac = @(Get-CimInstance Win32_NetworkAdapterConfiguration | Where-Object { $_.IPEnabled } | ForEach-Object { $_.MACAddress })
} | ConvertTo-Json -Compress -Depth 4
''',
      ],
    ).timeout(const Duration(seconds: 60));
    if (result.exitCode == 0) {
      final row = jsonDecode('${result.stdout}'.trim());
      if (row is Map) {
        info.addAll(row.map((key, value) => MapEntry('$key', value)));
      }
    }
  } catch (_) {}
  return info;
}

Directory quizMissDir() {
  final starts = <Directory>[
    Directory(currentAppDir()),
    Directory.current,
  ];
  for (final start in starts) {
    var dir = start;
    for (var i = 0; i < 8; i++) {
      final misses = Directory('${dir.path}\\quiz_misses');
      if (misses.existsSync() || Directory('${dir.path}\\samples').existsSync()) {
        return misses;
      }
      final parent = dir.parent;
      if (parent.path == dir.path) break;
      dir = parent;
    }
  }
  return Directory('${currentAppDir()}\\quiz_misses');
}

bool isMissFile(String name) {
  return RegExp(r'^(miss|learned)_[0-9_]+\.(png|txt)$', caseSensitive: false).hasMatch(name);
}

Future<void> reportMisses() async {
  final sources = localUpdateSources();
  if (sources.isEmpty) return;
  final dir = quizMissDir();
  if (!dir.existsSync()) return;
  final marker = File('${dir.path}\\.uploaded');
  final uploaded = marker.existsSync()
      ? marker.readAsLinesSync().map((line) => line.trim()).where((line) => line.isNotEmpty).toSet()
      : <String>{};
  final files = dir
      .listSync()
      .whereType<File>()
      .where((file) => isMissFile(file.uri.pathSegments.last))
      .toList()
    ..sort((a, b) => a.path.compareTo(b.path));
  for (final file in files) {
    final name = file.uri.pathSegments.last;
    if (uploaded.contains(name)) continue;
    var ok = true;
    for (final source in sources) {
      ok = await _postFile('$source/api/miss', file, name) && ok;
    }
    if (!ok) continue;
    uploaded.add(name);
    marker.writeAsStringSync('${uploaded.join('\n')}\n');
    AppLog.add('已上报未命中截图 $name');
  }
}

Future<bool> _postFile(String url, File file, String name) async {
  final client = HttpClient();
  try {
    final request = await client.postUrl(Uri.parse(url)).timeout(const Duration(seconds: 20));
    request.headers.set(HttpHeaders.userAgentHeader, 'warpath_helper');
    request.headers.set('X-Device-Id', deviceId());
    request.headers.set('X-App-Version', currentAppVersion());
    request.headers.set('X-File-Name', name);
    request.headers.contentType = ContentType.binary;
    request.add(await file.readAsBytes());
    final response = await request.close().timeout(const Duration(seconds: 30));
    await response.drain<void>();
    return response.statusCode == 200;
  } catch (_) {
    return false;
  } finally {
    client.close(force: true);
  }
}

Future<bool?> _postJson(String url, Map<String, dynamic> payload) async {
  final client = HttpClient();
  try {
    final request = await client.postUrl(Uri.parse(url)).timeout(const Duration(seconds: 12));
    request.headers.set(HttpHeaders.userAgentHeader, 'warpath_helper');
    request.headers.contentType = ContentType.json;
    request.add(utf8.encode(jsonEncode(payload)));
    final response = await request.close().timeout(const Duration(seconds: 12));
    final body = await response.transform(utf8.decoder).join().timeout(const Duration(seconds: 12));
    if (response.statusCode != 200) return null;
    final data = jsonDecode(body);
    if (data is! Map || data['ok'] != true) return null;
    return data['incremental'] == true;
  } catch (_) {
    return null;
  } finally {
    client.close(force: true);
  }
}
