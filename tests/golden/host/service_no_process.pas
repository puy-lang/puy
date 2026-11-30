// puy-test: no-process
program ServiceNoProcess;

// An isolate without Process cannot report even if its environment names a socket.
uses Puy.OS, Puy.Service;

begin
  SetEnvironmentVariable('NOTIFY_SOCKET', '@puy-test-notify');
  WriteLn(TService.Managed);
  TService.Ready;
  TService.Reloading;
  TService.Status('a'#13#10'b');
  TService.Stopping;
  TService.Watchdog;
  WriteLn('done');
end.
