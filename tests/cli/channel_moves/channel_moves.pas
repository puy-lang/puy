program ChannelMoves;

// What a channel between isolates copies (docs/spec/isolates.md 3.2, 14.1), seen in the peak of
// the memory of the process: Send copies the value of a variable; SendMoved, and Send of a
// temporary value, copy nothing that nothing else refers to. A value moved into a send that waits
// comes back when a deadline or a cancellation ends the wait. Through the puy command, whose host
// measures the memory and has a real clock. The peak is never reset, so what copies comes last.

uses
  System.SysUtils, Puy.Isolates, Puy.Runtime, Puy.Tasks;

const
  Size = 16000000;

type
  TPart = record
    Name: string;
    Data: TBytes;
  end;

var
  Before: Int64;

procedure Start;
begin
  Before := TMemory.Used;
end;

// How many times Size the peak is over the use of memory at Start
function Blocks: string;
begin
  Result := Format('%.1f', [(TMemory.Peak - Before) / Size]);
end;

function Make(Tag: Integer): TPart;
begin
  Result := Default(TPart);
  Result.Name := 'part ' + IntToStr(Tag);
  SetLength(Result.Data, Size);
  Result.Data[Size - 1] := Byte(Tag);
end;

function MakeBytes: TBytes;
begin
  SetLength(Result, Size);
  Result[0] := 9;
end;

// Receives as many values as it is told to, each only once told
function Receiver(Ch: TChannel<TPart>; Go: TChannel<Boolean>): ITask;
begin
  Result := TIsolate.Run(
    procedure
    begin
      while Go.Receive do
      begin
        var P := Ch.Receive;
        P.Data := nil;
        Go.Send(True);
      end;
    end);
end;

procedure TemporaryArray;
begin
  // The one block is the value itself
  var Arrays := TChannel<TBytes>.Create(1);
  TIsolate.Run(procedure begin Arrays.Send([1, 2]); end).Wait;
  WriteLn(Length(Arrays.Receive));
  Start;
  Arrays.Send(MakeBytes);
  var A := Arrays.Receive;
  WriteLn('temporary array: ', Blocks, ', ', Length(A), ' ', A[0]);
end;

procedure TemporaryRecord;
begin
  var Ch := TChannel<TPart>.Create(1);
  var Go := TChannel<Boolean>.Create;
  var W := Receiver(Ch, Go);
  Start;
  Ch.Send(Make(1));
  WriteLn('temporary record: ', Blocks);
  Go.Send(True);
  Go.Receive;
  Go.Send(False);
  W.Wait;
end;

procedure Kept(const How: string; E: Exception; const P: TPart);
begin
  WriteLn(How, ' ', E.ClassName, ': kept ', P.Name, ' ', Length(P.Data), ' ', P.Data[Size - 1]);
end;

procedure GivenUp;
begin
  var Ch := TChannel<TPart>.Create;
  var Go := TChannel<Boolean>.Create;
  var W := Receiver(Ch, Go);
  var P := Make(3);
  Start;
  WriteLn('before ', Blocks);
  try
    TTask.WithTimeout(30, procedure begin Ch.SendMoved(P); end);
  except
    on E: ETimeoutError do Kept('deadline', E, P);
  end;
  var G := TTask.Future(procedure begin Ch.SendMoved(P); end);
  TTask.Yield;
  WriteLn('while it waits ', Length(P.Data));
  G.Cancel;
  try
    G.Wait;
  except
    on E: ECanceledError do Kept('canceled', E, P);
  end;
  WriteLn('after ', Blocks);
  // Sent after all: neither wait given up left its value behind
  Go.Send(True);
  WriteLn('sent ', Ch.SendMoved(P));
  Go.Receive;
  Go.Send(False);
  W.Wait;
end;

procedure Copies;
begin
  var Ch := TChannel<TPart>.Create(1);
  var Go := TChannel<Boolean>.Create;
  var W := Receiver(Ch, Go);
  var P := Make(4);
  Start;
  Ch.Send(P);
  WriteLn('variable: ', Blocks, ', left ', Length(P.Data));
  Go.Send(True);
  Go.Receive;
  Go.Send(False);
  W.Wait;
end;

begin
  TemporaryArray;
  TemporaryRecord;
  GivenUp;
  Copies;
end.
