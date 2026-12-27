import 'dart:async';
import 'dart:convert';
import 'dart:io';

class BackendLaunch {
  BackendLaunch({required this.root, required this.executable});

  final Directory root;
  final File executable;
}

class BackendRunner {
  static final _active = <BackendRunner>{};

  static Future<void> stopForUpdate() async {
    await Future.wait(_active.toList().map((runner) => runner.stop()));
    for (var i = 0; i < 20 && _active.isNotEmpty; i++) {
      await Future<void>.delayed(const Duration(milliseconds: 50));
    }
    if (_active.isNotEmpty) {
      throw StateError('后台任务尚未退出，请停止任务后重试');
    }
  }

  Process? _process;
  StreamSubscription<String>? _stdout;
  StreamSubscription<String>? _stderr;

  bool get running => _process != null;

  static BackendLaunch? locate() {
    final starts = <Directory>[
      File(Platform.resolvedExecutable).parent,
      Directory.current,
    ];
    for (final start in starts) {
      var dir = start;
      for (var i = 0; i < 8; i++) {
        if (Directory('${dir.path}\\samples').existsSync()) {
          final packaged = File('${dir.path}\\warpath_helper.exe');
          final release = File('${dir.path}\\target\\release\\warpath_helper.exe');
          final debug = File('${dir.path}\\target\\debug\\warpath_helper.exe');
          if (packaged.existsSync()) {
            return BackendLaunch(root: dir, executable: packaged);
          }
          if (release.existsSync()) {
            return BackendLaunch(root: dir, executable: release);
          }
          if (debug.existsSync()) {
            return BackendLaunch(root: dir, executable: debug);
          }
        }
        final parent = dir.parent;
        if (parent.path == dir.path) {
          break;
        }
        dir = parent;
      }
    }
    return null;
  }

  Future<void> start({
    required BackendLaunch launch,
    required List<String> args,
    required void Function(String line) onLine,
    required void Function(int code) onExit,
  }) async {
    if (_process != null) {
      throw StateError('后端已在运行');
    }
    final process = await Process.start(
      launch.executable.path,
      args,
      workingDirectory: launch.root.path,
      runInShell: false,
      environment: {
        ...Platform.environment,
        'WARPATH_UI': '1',
      },
    );
    _process = process;
    _active.add(this);
    _stdout = process.stdout
        .transform(utf8.decoder)
        .transform(const LineSplitter())
        .listen(onLine);
    _stderr = process.stderr
        .transform(utf8.decoder)
        .transform(const LineSplitter())
        .listen(onLine);
    unawaited(process.exitCode.then((code) async {
      await _stdout?.cancel();
      await _stderr?.cancel();
      _stdout = null;
      _stderr = null;
      _process = null;
      _active.remove(this);
      onExit(code);
    }));
  }

  Future<void> stop() async {
    final process = _process;
    if (process == null) {
      return;
    }
    try {
      process.stdin.writeln('stop');
      await process.stdin.flush();
      await process.stdin.close();
    } catch (_) {}
    final exited = await process.exitCode.timeout(
      const Duration(seconds: 4),
      onTimeout: () {
        process.kill();
        return process.exitCode.timeout(
          const Duration(seconds: 2),
          onTimeout: () {
            process.kill(ProcessSignal.sigkill);
            return -1;
          },
        );
      },
    );
    if (exited == -1) {
      _process = null;
    }
  }
}
