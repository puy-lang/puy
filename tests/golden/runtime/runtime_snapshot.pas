// puy-test: no-net
program RuntimeSnapshot;

// TRuntime.Snapshot reads the runtime information at one time
// (docs/spec/stdlib/Puy.Runtime/README.md 5): the table of the settings (empty in the runner,
// which reads none), a setting the program changed through the API with the source rsApi, no
// TLS on a host without the network, and the sections of the process and of the isolate that
// asks (an isolate it starts sees itself and two isolates alive). SnapshotJson gives the same
// values as one line of JSON.

uses
  System.SysUtils, Puy.Runtime, Puy.Signals, Puy.Tasks, Puy.Isolates;

procedure ShowSettings(const S: TRuntimeSnapshot);
begin
  WriteLn('settings: ', Length(S.Settings));
  for var R in S.Settings do
    WriteLn('  ', R.Name, ' = ', R.Value, ' (', Ord(R.Source), ')');
end;

begin
  var S := TRuntime.Snapshot;
  WriteLn('schema: ', S.SchemaVersion);
  WriteLn('version: ', S.Runtime.Version = TRuntime.Version);
  WriteLn('build: ', (S.Runtime.Build = 'debug') or (S.Runtime.Build = 'release'));
  WriteLn('target: ', S.Runtime.Target <> '');
  ShowSettings(S);
  WriteLn('tls: ', S.Tls.Available, ' "', S.Tls.Store, '" ', Length(S.Tls.Added), ' ',
    Length(S.Tls.Excluded), ' "', S.Tls.BlocklistVersion, '" ', Length(S.Tls.BlocklistFiles));
  WriteLn('process: ', S.Process.Isolates, ' ', S.Process.MemoryLimit = TMemory.Limit);
  WriteLn('isolate: ', S.Isolate.Id, ' ', S.Isolate.Tasks, ' ', S.Isolate.AbandonedOperations,
    ' ', S.Isolate.MemoryUsed > 0, ' ', S.Isolate.MemoryLimit);
  WriteLn('logging: ', S.Logging.Level, ' ', S.Logging.Format, ' "', S.Logging.Output, '"');

  TSignals.ShutdownGrace := 250;
  ShowSettings(TRuntime.Snapshot);
  TSignals.ShutdownGrace := 3000;
  ShowSettings(TRuntime.Snapshot);

  var Child := TIsolate.Run<string>(
    function: string
    begin
      var C := TRuntime.Snapshot;
      Result := Format('child: %d %d %d', [C.Isolate.Id, C.Process.Isolates, C.Isolate.Tasks]);
    end);
  WriteLn(Child.Value);

  var T := TTask.Future(procedure begin TTask.Yield; end);
  WriteLn('tasks: ', TRuntime.Snapshot.Isolate.Tasks);
  T.Wait;

  var Json := TRuntime.SnapshotJson;
  WriteLn(Json.StartsWith('{"schema":"puy.runtime-info/1","runtime":{"version":"' +
    TRuntime.Version + '","target":"' + S.Runtime.Target + '","build":"' + S.Runtime.Build +
    '"},"settings":[],'));
  WriteLn(Json.Contains('"tls":{"available":false,"store":"","added":[],"excluded":[],' +
    '"blocklist_version":"","blocklist_files":[]},"process":{"memory_used":'));
  WriteLn(Json.Contains('"isolate":{"id":0,'));
  WriteLn(Json.EndsWith('"tasks":1,"abandoned_operations":0},' +
    '"logging":{"level":"info","format":"text","output":""}}'));
end.
