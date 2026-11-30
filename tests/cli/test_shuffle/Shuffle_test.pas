// Seed 1 runs these four tests in reverse table order; the file observes execution order.
unit Shuffle_test;

interface

implementation

uses System.IOUtils;

const OrderFile = 'execution-order.txt';

[Test]
procedure First;
begin
  WriteLn('first');
  Assert(TFile.Exists(OrderFile), 'the other tests must have run before First');
  Assert(TFile.ReadAllText(OrderFile) = 'DCB');
  Assert(False, 'expected failure for the repro command');
end;

[Test]
procedure Second;
begin
  TFile.AppendAllText(OrderFile, 'B');
  WriteLn('second');
end;

[Test]
procedure Third;
begin
  TFile.AppendAllText(OrderFile, 'C');
  WriteLn('third');
end;

[Test]
procedure Fourth;
begin
  TFile.AppendAllText(OrderFile, 'D');
  WriteLn('fourth');
end;

end.
