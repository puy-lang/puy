// puy-test: native-only, clock=0
program MessageStreamPipes;

// TMessageStream over two anonymous pipes (a pair of one-way streams): both sides may start
// by receiving, messages larger than the pipe buffer arrive whole, sends from several tasks
// are not interleaved, a receive timeout at a message boundary leaves the stream usable, and
// messages from a peer that already closed are still read.
uses
  System.SysUtils, System.Classes, Puy.IO.Pipes, Puy.IO.Messages, Puy.Tasks,
  System.Generics.Collections;

procedure Connect(out A, B: IMessageConnection; out AReader: TPipeReader);
begin
  var BReader: TPipeReader;
  var AWriter: TPipeWriter;
  var BWriter: TPipeWriter;
  TPipe.Create(AReader, BWriter);
  TPipe.Create(BReader, AWriter);
  A := TMessageStream.Create(AReader, AWriter);
  B := TMessageStream.Create(BReader, BWriter);
end;

function Text(const Data: TBytes): string;
begin
  Result := TEncoding.UTF8.GetString(Data);
end;

begin
  var A: IMessageConnection;
  var B: IMessageConnection;
  var AReader: TPipeReader;
  Connect(A, B, AReader);

  // Both sides start by receiving: each sends its greeting before reading the other's.
  var Side := B;
  var Echo := TTask.Future<Integer>(
    function: Integer
    begin
      Result := 0;
      var Message: TBytes := nil;
      while Side.ReceiveMessage(Message) do
      begin
        Inc(Result);
        Side.SendMessage(TEncoding.UTF8.GetBytes('echo ' + IntToStr(Length(Message))));
      end;
      Side.CloseSend;
    end);
  var Message: TBytes;
  A.SendMessage(TEncoding.UTF8.GetBytes('hello'));
  WriteLn(A.ReceiveMessage(Message), ' ', Text(Message));

  // Larger than the pipe buffer; the peer reads it while this side writes.
  var Big: TBytes;
  SetLength(Big, 300 * 1024);
  Big[High(Big)] := 7;
  A.SendMessage(Big);
  WriteLn(A.ReceiveMessage(Message), ' ', Text(Message));

  // Several tasks send at once; each message arrives whole.
  TTask.Group(
    procedure(G: TTaskGroup)
    begin
      for var I := 1 to 4 do
      begin
        var N := I;
        G.Future(
          procedure
          begin
            var Data: TBytes;
            SetLength(Data, N * 70000);
            A.SendMessage(Data);
          end);
      end;
    end);
  var Sizes: TArray<string> := nil;
  for var I := 1 to 4 do
  begin
    A.ReceiveMessage(Message);
    Sizes := Sizes + [Text(Message)];
  end;
  TArray.Sort<string>(Sizes);
  WriteLn(string.Join(', ', Sizes));

  // A timeout while waiting for the next message leaves the stream at a boundary.
  AReader.ReadTimeout := 50;
  try
    A.ReceiveMessage(Message);
  except
    on E: ETimeoutError do WriteLn(E.ClassName);
  end;
  AReader.ReadTimeout := -1;
  A.SendMessage(nil);
  WriteLn(A.ReceiveMessage(Message), ' ', Text(Message));

  A.CloseSend;
  WriteLn('end: ', A.ReceiveMessage(Message), ', echoed: ', Echo.Value);
  A.Close;
  B.Close;

  // The peer sends its messages and closes before this side starts: writing this side's
  // greeting fails, which breaks only the sending side, and the messages are still read.
  Connect(A, B, AReader);
  B.SendMessage(TEncoding.UTF8.GetBytes('left behind'));
  B.Close;
  WriteLn(A.ReceiveMessage(Message), ' ', Text(Message));
  WriteLn('end: ', A.ReceiveMessage(Message));
  try
    A.SendMessage(nil);
  except
    on E: EMessageStreamError do WriteLn(E.ClassName, ': ', E.Message);
  end;
  A.Close;
end.
