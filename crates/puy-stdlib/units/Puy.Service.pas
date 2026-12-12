unit Puy.Service;

// Service manager notifications (docs/spec/stdlib/Puy.Service/README.md).

interface

type
  TService = class abstract
  public
    class procedure Ready; static;
    class procedure Reloading; static;
    class procedure Stopping; static;
    class procedure Status(const Text: string); static;
    class procedure Watchdog; static;
    class function WatchdogInterval: Integer; static;
    class function Managed: Boolean; static;
  end;

implementation

uses
  Puy.OS,
  Puy.Platform,
  Puy.Service.Native,
  System.SysUtils;

procedure Send(const State: string);
begin
  var Socket := GetEnvironmentVariable('NOTIFY_SOCKET');
  if Socket <> '' then
    Notify(Socket, State);
end;

class procedure TService.Ready;
begin
  Send('READY=1');
end;

class procedure TService.Reloading;
begin
  Send('RELOADING=1');
end;

class procedure TService.Stopping;
begin
  Send('STOPPING=1');
end;

class procedure TService.Status(const Text: string);
begin
  var Line := StringReplace(Text, #13, ' ', [TReplaceFlag.rfReplaceAll]);
  Send('STATUS=' + StringReplace(Line, #10, ' ', [TReplaceFlag.rfReplaceAll]));
end;

class procedure TService.Watchdog;
begin
  Send('WATCHDOG=1');
end;

class function TService.Managed: Boolean;
begin
  var Socket := GetEnvironmentVariable('NOTIFY_SOCKET');
  Result := (Socket <> '') and TCapabilities.Process and Notify(Socket, '');
end;

// The SysUtils integer parsers also accept hexadecimal and leading whitespace.
function TryDecimal(const S: string; out Value: UInt64): Boolean;
begin
  Value := 0;
  if S = '' then
    Exit(False);
  for var I := 1 to Length(S) do
    if not (S[I] in ['0'..'9']) then
      Exit(False);
  Result := UInt64.TryParse(S, Value);
end;

function WatchdogForThisProcess: Boolean;
begin
  var PidText := GetEnvironmentVariable('WATCHDOG_PID');
  if PidText <> '' then
  begin
    var Pid: UInt64;
    Exit(TryDecimal(PidText, Pid) and (Pid = GetProcessId));
  end;

  // GetEnvironmentVariable returns the same value for an empty variable and an absent one.
  var OnWindows := TOSVersion.Platform = TOSVersion.TPlatform.pfWindows;
  for var Entry in GetEnvironmentVariables do
    if (Entry.Name = 'WATCHDOG_PID') or (OnWindows and SameText(Entry.Name, 'WATCHDOG_PID')) then
      Exit(False);
  Result := True;
end;

class function TService.WatchdogInterval: Integer;
begin
  var Usec: UInt64;
  if not TryDecimal(GetEnvironmentVariable('WATCHDOG_USEC'), Usec) or (Usec = 0) or
      not WatchdogForThisProcess then
    Exit(-1);
  var Msec := Usec div 1000;
  if Msec > MaxInt then
    Exit(MaxInt);
  Result := Integer(Msec);
end;

end.
