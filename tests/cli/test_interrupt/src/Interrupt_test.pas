// SIGINT nobody watches interrupts `puy test` (docs/design/process.md 7.4): no test starts after
// it, the test it interrupted is named but not reported, and the run ends by the signal (exit
// status 130). Real tests must not signal their own process (other tests run in it too); this
// one runs with `--jobs 1`.
unit Interrupt_test;

interface

implementation

uses
  System.SysUtils, Puy.Process;

[Test]
procedure First;
begin
  WriteLn('first');
end;

[Test]
procedure Second;
begin
  // The shell's parent is the puy process
  TCommand.Create('/bin/sh').Args(['-c', 'kill -INT $PPID']).Status;
  Sleep(60000);
end;

[Test]
procedure Third;
begin
  WriteLn('never runs');
end;

end.
