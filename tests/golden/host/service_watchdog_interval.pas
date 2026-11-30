program ServiceWatchdogInterval;

// The isolate's watchdog environment controls the interval even without a socket.
uses System.SysUtils, Puy.OS, Puy.Service;

procedure CheckInterval(const Text: string);
begin
  SetEnvironmentVariable('WATCHDOG_USEC', Text);
  WriteLn(TService.WatchdogInterval);
end;

begin
  RemoveEnvironmentVariable('NOTIFY_SOCKET');
  RemoveEnvironmentVariable('WATCHDOG_PID');
  RemoveEnvironmentVariable('WATCHDOG_USEC');
  WriteLn(TService.WatchdogInterval);
  CheckInterval('2000000');
  CheckInterval('1500');
  CheckInterval('999');
  CheckInterval('0');
  CheckInterval('');
  CheckInterval('-1');
  CheckInterval('abc');
  CheckInterval('$1000');
  CheckInterval('99999999999999');
  CheckInterval('18446744073709551615');
  CheckInterval('18446744073709551616');

  SetEnvironmentVariable('WATCHDOG_USEC', '2000000');
  SetEnvironmentVariable('WATCHDOG_PID', IntToStr(GetProcessId));
  WriteLn(TService.WatchdogInterval);
  SetEnvironmentVariable('WATCHDOG_PID', IntToStr(Int64(GetProcessId) + 1));
  WriteLn(TService.WatchdogInterval);
  SetEnvironmentVariable('WATCHDOG_PID', 'x');
  WriteLn(TService.WatchdogInterval);
  SetEnvironmentVariable('WATCHDOG_PID', '');
  WriteLn(TService.WatchdogInterval);
  RemoveEnvironmentVariable('WATCHDOG_PID');
  WriteLn(TService.WatchdogInterval);
end.
