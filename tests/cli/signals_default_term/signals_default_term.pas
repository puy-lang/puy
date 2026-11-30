program SignalsDefaultTerm;

// SIGTERM nobody watches ends the program the same way: the EInterrupted that leaves the
// program is not reported, the output written so far is flushed, and the program ends by
// SIGTERM (exit status 143).
uses
  System.SysUtils, Puy.Process;

begin
  WriteLn('before');
  TCommand.Create('/bin/sh').Args(['-c', 'kill -TERM $PPID']).Status;
  Sleep(60000);
  WriteLn('not reached');
end.
