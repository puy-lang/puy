// puy-test: clock=0
program BytesCopyLentParked;

// TBytesStream.Read into a buffer whose element is lent to a var parameter by a task that is not
// running raises EAliasError (from BytesCopy) naming that element; a range beside it is written
// (docs/spec/bytecode.md 2.22, I109; docs/spec/tasks.md 2.3).

uses
  System.SysUtils, System.Classes, Puy.Tasks, Puy.Isolates;

var
  B: TBytes;
  Ready, Go: TChannel<Integer>;

procedure Hold(var X: Byte);
begin
  Ready.Send(1);
  // Waits, still holding X, while the main task writes the buffer
  Go.Receive;
end;

procedure Show(S: TBytesStream; const What: string; Dst, Count: Integer);
begin
  S.Position := 0;
  try
    S.Read(B, Dst, Count);
    WriteLn(What, ' read ', B[Dst]);
  except
    on E: EAliasError do
      WriteLn(What, ' ', E.ClassName, ': ', E.Message);
  end;
end;

var
  Data: TBytes;
  I: Integer;
begin
  SetLength(B, 8);
  SetLength(Data, 8);
  for I := 0 to 7 do
    Data[I] := 7 + I;
  var S := TBytesStream.Create(Data);
  Ready := TChannel<Integer>.Create;
  Go := TChannel<Integer>.Create;
  var P := TTask.Future(
    procedure
    begin
      Hold(B[3]);
    end);
  Ready.Receive;
  Show(S, 'all', 0, 8);
  Show(S, 'upper', 2, 6);
  Show(S, 'lower', 0, 3);
  Go.Send(0);
  P.Wait;
  Show(S, 'given back', 0, 8);
end.
