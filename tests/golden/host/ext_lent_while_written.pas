// puy-test: test-fs=slow, clock=0
program ExtLentWhileWritten;

// An array that a write to a file still reads is not lent: it is given to an extension. Lending
// one of its elements meanwhile is told apart from that, and raises EAliasError
// (docs/spec/types.md 3).

uses
  System.SysUtils, System.IOUtils, Puy.Bytes, Puy.Tasks;

var
  Data: TBytes;

procedure Find;
begin
  try
    WriteLn(BytesIndexOf(Data, 9));
  except
    on E: EAliasError do
      WriteLn(E.ClassName, ': ', E.Message);
  end;
end;

procedure Lent(var X: Byte);
begin
  X := 9;
  Find;
end;

procedure Hold(var X: Byte);
begin
  Sleep(5);
end;

begin
  SetLength(Data, 8192);
  Data[5] := 7;
  var T := TTask.Future(procedure begin TFile.WriteAllBytes('a.bin', Data); end);
  Sleep(1);
  WriteLn(BytesIndexOf(Data, 7));
  Lent(Data[3]);
  WriteLn(BytesIndexOf(Data, 9));
  TDirectory.CreateDirectory('/gate1');
  T.Wait;
  WriteLn(BytesIndexOf(TFile.ReadAllBytes('a.bin'), 9));

  // Lent by a task that waits, given by another
  T := TTask.Future(procedure begin Hold(Data[3]); end);
  Sleep(1);
  Find;
  T.Wait;
  Find;
end.
