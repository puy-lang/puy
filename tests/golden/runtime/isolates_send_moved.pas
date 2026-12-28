program IsolatesSendMoved;

// TChannel<T>.SendMoved(V) sends the value of a variable without copying what nothing else
// refers to and leaves the variable empty (docs/spec/isolates.md 3.2, 14.1). It returns whether
// the contents of every string and dynamic array moved. When the value is not sent, the variable
// has it back, still shared with whatever it was shared with. A Send that waits and is woken
// without being taken (a channel moved out of the heap) loses no value.

uses
  System.SysUtils, Puy.Tasks, Puy.Isolates;

type
  TImage = record
    Name: string;
    Width: Integer;
    Pixels: TArray<Cardinal>;
  end;
  TPoint = record
    X, Y: Integer;
  end;
  TLine = record
    Points: array[0..1] of TPoint;
    Labels: array[0..1] of string;
  end;
  TRequest = record
    Reply: TChannel<string>;
    Data: TBytes;
  end;
  TNote = record
    Error: Exception;
    Data: TBytes;
  end;

var
  Global: TBytes;

function MakeBytes(N: Integer): TBytes;
begin
  SetLength(Result, N);
  for var I := 0 to N - 1 do
    Result[I] := Byte(I);
end;

function MakeImage(N: Integer): TImage;
begin
  Result := Default(TImage);
  Result.Name := 'image ' + IntToStr(N);
  Result.Width := N;
  SetLength(Result.Pixels, N);
  for var I := 0 to N - 1 do
    Result.Pixels[I] := Cardinal(I * 3);
end;

function MakeLine: TLine;
begin
  Result := Default(TLine);
  Result.Points[1].Y := 4;
  Result.Labels[0] := 'a' + IntToStr(1);
  Result.Labels[1] := 'b' + IntToStr(2);
end;

function MakeImages: TArray<TImage>;
begin
  Result := [MakeImage(7), MakeImage(8)];
end;

function MakeNames: TArray<string>;
begin
  Result := ['x' + IntToStr(1), 'y' + IntToStr(2)];
end;

function Sum(const A: TBytes): Integer;
begin
  Result := 0;
  for var B in A do
    Result := Result + B;
end;

procedure Show(E: Exception);
begin
  WriteLn(E.ClassName, ': ', E.Message);
end;

// The report of an isolate on what it received
function Echo(Ch: TChannel<TBytes>; Back: TChannel<string>): ITask;
begin
  Result := TIsolate.Run(
    procedure
    begin
      for var A in Ch do
        Back.Send(IntToStr(Length(A)) + ' bytes, sum ' + IntToStr(Sum(A)));
      Back.Close;
    end);
end;

procedure MovesAndShares;
begin
  var Ch := TChannel<TBytes>.Create(4);
  var Back := TChannel<string>.Create(4);
  var W := Echo(Ch, Back);
  var A := MakeBytes(100);
  WriteLn('moved ', Ch.SendMoved(A), ', left ', Length(A), ': ', Back.Receive);
  // The variable is used again
  A := MakeBytes(10);
  var B := A;
  WriteLn('shared ', Ch.SendMoved(A), ', left ', Length(A), ' and ', Length(B), ' ', Sum(B), ': ',
      Back.Receive);
  // Now only B refers to it
  WriteLn('moved ', Ch.SendMoved(B), ', left ', Length(B), ': ', Back.Receive);
  WriteLn('empty ', Ch.SendMoved(B), ': ', Back.Receive);
  Global := MakeBytes(20);
  WriteLn('global ', Ch.SendMoved(Global), ', left ', Length(Global), ': ', Back.Receive);
  // Temporary values, sent without writing anything else
  Ch.Send(MakeBytes(30));
  Ch.Send([1, 2, 3]);
  B := MakeBytes(40);
  Ch.Send(B[10..19]);
  Ch.Send(B);
  for var I := 1 to 4 do
    WriteLn('sent: ', Back.Receive);
  WriteLn('left ', Length(B), ' ', Sum(B));
  Ch.Close;
  W.Wait;
end;

procedure Records;
begin
  var Images := TChannel<TImage>.Create;
  var Lines := TChannel<TLine>.Create;
  var Back := TChannel<string>.Create(8);
  var W := TIsolate.Run(
    procedure
    begin
      for var I in Images do
        Back.Send(Format('%s %d %d %d', [I.Name, I.Width, Length(I.Pixels), I.Pixels[High(I.Pixels)]]));
      for var L in Lines do
        Back.Send(Format('%d %s%s', [L.Points[1].Y, L.Labels[0], L.Labels[1]]));
      Back.Close;
    end);
  var I := MakeImage(5);
  WriteLn('image moved ', Images.SendMoved(I), ', left "', I.Name, '" ', I.Width, ' ', Length(I.Pixels));
  I := MakeImage(6);
  var P := I.Pixels;
  WriteLn('image shared ', Images.SendMoved(I), ', left ', Length(I.Pixels), ' and ', Length(P));
  // The parts of a record and the elements of an array too
  var All := MakeImages;
  WriteLn('element moved ', Images.SendMoved(All[1]), ', left ', Length(All[0].Pixels), ' and ',
      Length(All[1].Pixels));
  Images.Send(MakeImage(9));
  Images.Close;
  var L := MakeLine;
  WriteLn('line moved ', Lines.SendMoved(L), ', left ', L.Points[1].Y, ' "', L.Labels[1], '"');
  Lines.Close;
  for var S in Back do
    WriteLn('  ', S);
  W.Wait;
end;

procedure OtherTypes;
begin
  // Types without strings and dynamic arrays, a string array (made again, not copied), a constant
  // string (which the program keeps), an exception (whose message is copied)
  var Ints := TChannel<Integer>.Create(1);
  var Names := TChannel<TArray<string>>.Create(1);
  var Texts := TChannel<string>.Create(2);
  var Notes := TChannel<TNote>.Create(1);
  WriteLn('capacity ', TIsolate.Run<Integer>(
    function: Integer
    begin
      Result := Ints.Capacity + Names.Capacity + Texts.Capacity + Notes.Capacity;
    end).Value);
  var N := 5;
  WriteLn('integer ', Ints.SendMoved(N), ', left ', N, ': ', Ints.Receive);
  var A := MakeNames;
  WriteLn('strings ', Names.SendMoved(A), ', left ', Length(A), ': ', Names.Receive[1]);
  var S := 'constant';
  WriteLn('constant ', Texts.SendMoved(S), ', left "', S, '": ', Texts.Receive);
  S := '日本' + IntToStr(3);
  WriteLn('wide ', Texts.SendMoved(S), ', left "', S, '": ', Texts.Receive);
  var Note := Default(TNote);
  Note.Error := Exception.Create('n' + IntToStr(4));
  Note.Data := MakeBytes(3);
  WriteLn('exception ', Notes.SendMoved(Note), ', left ', Note.Error = nil, ' ', Length(Note.Data),
      ': ', Notes.Receive.Error.Message);
end;

procedure RequestWithReply;
begin
  // A value that holds an object (the channel to answer on) and an array: the array moves
  var Ch := TChannel<TRequest>.Create;
  var W := TIsolate.Run(
    procedure
    begin
      for var Q in Ch do
        Q.Reply.Send('sum ' + IntToStr(Sum(Q.Data)));
    end);
  var R := Default(TRequest);
  R.Reply := TChannel<string>.Create(1);
  var Reply := R.Reply;
  for var K := 1 to 2 do
  begin
    R.Reply := Reply;
    R.Data := MakeBytes(K * 5);
    WriteLn('request moved ', Ch.SendMoved(R), ', left ', R.Reply = nil, ' ', Length(R.Data), ': ',
        Reply.Receive);
  end;
  Ch.Close;
  W.Wait;
end;

procedure WithinTheIsolate;
begin
  // Nothing is copied within the isolate, shared or not, and the variable is empty all the same
  var Ch := TChannel<TBytes>.Create(1);
  var A := MakeBytes(4);
  var B := A;
  WriteLn('within ', Ch.SendMoved(A), ', left ', Length(A), ' and ', Length(B));
  var C := Ch.Receive;
  C[0] := 9;
  WriteLn('one array: ', B[0]);
  Ch.Close;
  try
    Ch.SendMoved(B);
  except
    on E: EChannelClosed do Show(E);
  end;
  WriteLn('kept ', Length(B));
end;

procedure NotSent;
begin
  // Closed before the send, then while it waits: the variable has the same array as before
  var Ch := TChannel<TBytes>.Create;
  var Images := TChannel<TImage>.Create;
  var Go := TChannel<Boolean>.Create;
  var W := TIsolate.Run(
    procedure
    begin
      Go.Receive;
      Ch.Close;
      Go.Receive;
      Images.Close;
    end);
  var A := MakeBytes(50);
  var B := A;
  TTask.Future(procedure begin Go.Send(True); end);
  try
    Ch.SendMoved(A);
  except
    on E: EChannelClosed do Show(E);
  end;
  A[0] := 7;
  WriteLn('kept ', Length(A), ', still shared ', B[0]);
  try
    Ch.SendMoved(A);
  except
    on E: EChannelClosed do Show(E);
  end;
  WriteLn('kept ', Length(A), ' ', Sum(A));
  // The contents had moved into the value waiting in the channel, and come back
  var I := MakeImage(4);
  TTask.Future(procedure begin Go.Send(True); end);
  try
    Images.SendMoved(I);
  except
    on E: EChannelClosed do Show(E);
  end;
  WriteLn('kept ', I.Name, ' ', I.Width, ' ', Length(I.Pixels), ' ', I.Pixels[3]);
  W.Wait;
end;

procedure SentWhileStarting;
begin
  // The first Send meets the channel moving out of the heap, or the isolate not receiving yet
  for var Round := 1 to 20 do
  begin
    var Ch := TChannel<TBytes>.Create;
    var F := TIsolate.Run<Integer>(
      function: Integer
      begin
        Result := 0;
        for var A in Ch do
          Result := Result + Length(A);
      end);
    var A := MakeBytes(Round);
    if not Ch.SendMoved(A) then
      WriteLn('copied');
    Ch.Send(MakeBytes(100));
    Ch.Close;
    if F.Value <> 100 + Round then
      WriteLn('lost a value: ', F.Value);
  end;
end;

procedure WokenByAnotherChannel;
begin
  // While a task waits to send, others move unrelated channels out of the heap: every wait of the
  // isolate is woken, and the send goes on with the value it had. The other isolate receives only
  // when told to
  var Ch := TChannel<TImage>.Create;
  var Go := TChannel<Boolean>.Create;
  var F := TIsolate.Run<string>(
    function: string
    begin
      Go.Receive;
      Result := '';
      for var I in Ch do
        Result := Result + I.Name + ' ' + IntToStr(Length(I.Pixels)) + ', ';
    end);
  var Sender := TTask.Future(
    procedure
    begin
      var I := MakeImage(11);
      WriteLn('waited and moved ', Ch.SendMoved(I));
      Ch.Send(MakeImage(12));
    end);
  TTask.Yield;
  for var K := 1 to 3 do
  begin
    var Other := TChannel<Integer>.Create(1);
    Other.Send(K);
    TIsolate.Run(procedure begin Other.Receive; end).Wait;
  end;
  Go.Send(True);
  Sender.Wait;
  Ch.Close;
  WriteLn(F.Value);
end;

procedure MovedOutWhileWaiting;
begin
  // The task waits within the isolate when the channel moves out: the value it held moves
  var Ch := TChannel<TImage>.Create;
  var Sender := TTask.Future(
    procedure
    begin
      var I := MakeImage(13);
      WriteLn('moved ', Ch.SendMoved(I), ', left ', Length(I.Pixels));
    end);
  TTask.Yield;
  var F := TIsolate.Run<Integer>(function: Integer begin Result := Length(Ch.Receive.Pixels); end);
  Sender.Wait;
  WriteLn('received ', F.Value);
end;

procedure LeftAlone;
begin
  // The other isolate ends while the task waits to send: the value comes back
  var Ch := TChannel<TBytes>.Create;
  var W := TIsolate.Run(procedure begin Ch.Receive; end);
  var A := MakeBytes(6);
  Ch.SendMoved(A);
  A := MakeBytes(8);
  try
    Ch.SendMoved(A);
  except
    on E: EDeadlockError do Show(E);
  end;
  WriteLn('kept ', Length(A), ' ', Sum(A));
  W.Wait;
end;

function MemoryFilledWhileWaiting(Ch: TChannel<TImage>): string;
begin
  // Another task fills the memory of the isolate while the send waits: the value comes back all
  // the same, though it was the isolate's own memory that the others took. (How the send ended is
  // not shown: there may be no memory for ECanceledError itself.)
  var I := MakeImage(100000);
  var Sender := TTask.Future(procedure begin Ch.SendMoved(I); end);
  TTask.Yield;
  var Hog: TArray<TBytes>;
  SetLength(Hog, 1000);
  var N := 0;
  var Size := 65536;
  while Size > 0 do
    try
      SetLength(Hog[N], Size);
      Inc(N);
    except
      on E: EOutOfMemory do
        Size := Size div 2;
    end;
  Sender.Cancel;
  try
    Sender.Wait;
  except
    on E: Exception do
      SetLength(Hog, 0);
  end;
  Result := Format('memory filled: kept %s %d %d', [I.Name, Length(I.Pixels), I.Pixels[99999]]);
end;

procedure MemoryFilled;
begin
  var O := Default(TIsolateOptions);
  O.MemoryLimit := 4000000;
  WriteLn(TIsolate.Run<string>(
    function: string
    begin
      Result := MemoryFilledWhileWaiting(TChannel<TImage>.Create);
    end, O).Value);
  var Ch := TChannel<TImage>.Create;
  WriteLn(TIsolate.Run<string>(
    function: string
    begin
      Result := MemoryFilledWhileWaiting(Ch);
    end, O).Value);
  WriteLn('capacity ', Ch.Capacity);
end;

begin
  MovesAndShares;
  Records;
  OtherTypes;
  RequestWithReply;
  WithinTheIsolate;
  NotSent;
  SentWhileStarting;
  WokenByAnotherChannel;
  MovedOutWhileWaiting;
  LeftAlone;
  MemoryFilled;
end.
