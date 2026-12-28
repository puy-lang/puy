// The third test signals the runner after the second has finished.
// The first is still running, so the second report is waiting for its turn.
unit Interrupt_test;

interface

implementation

uses
  System.SysUtils, Puy.Process;

[Test]
procedure First;
begin
  Sleep(60000);
end;

[Test]
procedure Second;
begin
end;

[Test]
procedure Third;
begin
  // The shell's parent is the puy process
  TCommand.Create('/bin/sh').Args(['-c', 'kill -INT $PPID']).Status;
  Sleep(60000);
end;

end.
