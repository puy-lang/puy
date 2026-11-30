program ServiceUnmanaged;

// Reports are harmless when this isolate has no notification socket.
uses Puy.OS, Puy.Service;

begin
  RemoveEnvironmentVariable('NOTIFY_SOCKET');
  WriteLn(TService.Managed);
  TService.Ready;
  TService.Reloading;
  TService.Status('a'#10'b');
  TService.Stopping;
  TService.Watchdog;
  WriteLn('done');
end.
