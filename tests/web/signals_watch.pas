program SignalsWatch;

// The signals the page sends (`run.signal`, `run.interrupt`; docs/spec/web.md 4.8) reach the
// watchers of TSignals.Watch: a wait, the queue in the order of arrival (an unread signal is not
// queued again), every watcher of a signal, and a select. The program then ends as it wants.

uses System.SysUtils, Puy.Platform, Puy.Signals, Puy.Tasks;

function Name(Signal: TSignal): string;
begin
  case Signal of
    TSignal.sigHup: Result := 'SIGHUP';
    TSignal.sigInt: Result := 'SIGINT';
    TSignal.sigQuit: Result := 'SIGQUIT';
    TSignal.sigUsr1: Result := 'SIGUSR1';
    TSignal.sigUsr2: Result := 'SIGUSR2';
    TSignal.sigTerm: Result := 'SIGTERM';
    TSignal.sigChld: Result := 'SIGCHLD';
    TSignal.sigWinch: Result := 'SIGWINCH';
  else
    Result := 'another signal';
  end;
end;

begin
  // Watching works without process control
  WriteLn('process control: ', TCapabilities.Process);
  var All := TSignals.Watch(
    [
      TSignal.sigHup,
      TSignal.sigInt,
      TSignal.sigQuit,
      TSignal.sigUsr1,
      TSignal.sigUsr2,
      TSignal.sigTerm,
      TSignal.sigChld,
      TSignal.sigWinch
    ]);
  var Hup := TSignals.Watch([TSignal.sigHup]);
  WriteLn('ready');
  WriteLn('received ', Name(All.Receive));
  Sleep(200);
  var Signal: TSignal;
  while All.TryReceive(Signal) do
    WriteLn('queued ', Name(Signal));
  while Hup.TryReceive(Signal) do
    WriteLn('the other watcher: ', Name(Signal));
  WriteLn('selecting');
  var Receiving := All.Receiving;
  if TTask.Select([Receiving, TTask.After(10000)]) = 0 then
    WriteLn('selected ', Name(Receiving.Value));
  WriteLn('serving');
  WriteLn('stopping on ', Name(All.Receive));
end.
