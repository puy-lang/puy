program SignalsReceive;

// Signals sent to the puy process reach its watchers: each watched signal, every watcher of
// it, one entry for a signal sent twice unread, a select. While watched, SIGINT, SIGTERM and
// the rest do not end the process.
uses
  System.SysUtils, Puy.Process, Puy.Signals, Puy.Tasks;

const
  Names: array[TSignal] of string = ('HUP', 'INT', 'QUIT', 'ILL', 'TRAP', 'ABRT', 'BUS', 'FPE',
    'KILL', 'USR1', 'SEGV', 'USR2', 'PIPE', 'ALRM', 'TERM', 'CHLD', 'CONT', 'STOP', 'TSTP',
    'TTIN', 'TTOU', 'WINCH', 'OTHER');

// Sends the signals to this process from a shell, which is its child.
procedure Send(const Signals: array of TSignal);
var
  Script: string;
begin
  Script := '';
  for var S in Signals do
    Script := Script + 'kill -' + Names[S] + ' $PPID; ';
  TCommand.Create('/bin/sh').Args(['-c', Script]).Status;
end;

// Gives a signal sent already the time to arrive.
procedure Settle;
begin
  TTask.Select([TTask.After(100)]);
end;

begin
  var Watched: TArray<TSignal> := [TSignal.sigHup, TSignal.sigInt, TSignal.sigQuit,
    TSignal.sigUsr1, TSignal.sigUsr2, TSignal.sigTerm, TSignal.sigWinch];
  var W := TSignals.Watch([TSignal.sigHup, TSignal.sigInt, TSignal.sigQuit, TSignal.sigUsr1,
    TSignal.sigUsr2, TSignal.sigTerm, TSignal.sigWinch]);
  for var S in Watched do
  begin
    Send([S]);
    WriteLn(Names[W.Receive]);
  end;

  // Sent twice before it is read: queued once. The kernel need not hand different signals
  // over in the order they were sent, so read until both kinds came, then look for more
  Send([TSignal.sigUsr1, TSignal.sigUsr1]);
  Send([TSignal.sigUsr2]);
  var Got: TSignalSet := [];
  var Count := 0;
  while Got <> [TSignal.sigUsr1, TSignal.sigUsr2] do
  begin
    Include(Got, W.Receive);
    Inc(Count);
  end;
  var Rest: TSignal;
  WriteLn(Count, ' ', W.TryReceive(Rest), ' ', Ord(Rest));

  // Every watcher of a signal gets it
  var Other := TSignals.Watch([TSignal.sigUsr2]);
  Send([TSignal.sigUsr2]);
  WriteLn(Names[W.Receive], ' ', Names[Other.Receive]);
  Other.Close;

  // A select that waits for it
  var C := W.Receiving;
  TTask.Detached(
    procedure
    begin
      Settle;
      Send([TSignal.sigTerm]);
    end);
  WriteLn(TTask.Select([C, TTask.After(10000)]), ' ', Names[C.Value]);

  // A signal sent after the last watcher closed does not end the process: SIGWINCH's default
  // is to ignore it (that the disposition is put back is checked by the runtime's unit tests)
  W.Close;
  Send([TSignal.sigWinch]);
  Settle;
  WriteLn('done');
end.
