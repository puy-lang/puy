program MessageStreamErrors;

// What TMessageStream refuses to read: a stream that is not a Puy message stream, another
// version, a message over the limit, unknown frames, and streams that end early (including
// at a frame boundary without the end of messages). Each marks the receiving side broken.
uses
  System.SysUtils, System.Classes, Puy.IO.Messages;

function Raw(const Values: array of Byte): TBytes;
begin
  SetLength(Result, Length(Values));
  for var I := 0 to High(Values) do
    Result[I] := Values[I];
end;

const
  Greeting: array[0..7] of Byte = ($50, $55, $59, $4D, 0, 1, 0, 0);

function Greeted(const Values: array of Byte): TBytes;
begin
  SetLength(Result, Length(Greeting) + Length(Values));
  for var I := 0 to High(Greeting) do
    Result[I] := Greeting[I];
  for var I := 0 to High(Values) do
    Result[Length(Greeting) + I] := Values[I];
end;

function Open(const Bytes: TBytes; MaxMessageSize: Integer = 0): TMessageStream;
begin
  var Data := TMemoryStream.Create;
  if Length(Bytes) > 0 then
    Data.WriteBuffer(Bytes, Length(Bytes));
  Data.Position := 0;
  var Options := TMessageStreamOptions.Default;
  if MaxMessageSize > 0 then
    Options.MaxMessageSize := MaxMessageSize;
  Result := TMessageStream.Create(Data, TMemoryStream.Create, Options);
end;

// Receives until the end or an error, then tries once more to show the broken mark.
procedure Check(const Title: string; const Bytes: TBytes; MaxMessageSize: Integer = 0);
begin
  Write(Title, ': ');
  var Conn := Open(Bytes, MaxMessageSize);
  var Message: TBytes;
  try
    while Conn.ReceiveMessage(Message) do
      Write('message (', Length(Message), ') ');
    WriteLn('end');
    Exit;
  except
    on E: EMessageStreamError do WriteLn(E.ClassName, ': ', E.Message);
  end;
  try
    Conn.ReceiveMessage(Message);
  except
    on E: EMessageStreamError do WriteLn('  again: ', E.Message);
  end;
  // The sending side does not depend on the receiving side.
  Conn.SendMessage(Raw([1]));
  WriteLn('  send after the failure: ok');
end;

begin
  Check('empty', nil);
  Check('short greeting', Raw([$50, $55, $59]));
  Check('short and not a message stream', Raw([$50, $41]));
  Check('not a message stream', Raw([$48, $54, $54, $50, $2F, $31, $2E, $31]));
  Check('lower case magic', Raw([$70, $75, $79, $6D, 0, 1, 0, 0]));
  Check('version 2', Raw([$50, $55, $59, $4D, 0, 2, 0, 0, 1]));
  Check('version 256', Raw([$50, $55, $59, $4D, 1, 0, 0, 0, 1]));
  Check('reserved bytes are not checked', Raw([$50, $55, $59, $4D, 0, 1, $AB, $CD, 1]));
  Check('greeting only', Greeted([]));
  Check('after a message', Greeted([0, 0, 0, 0, 1, 7]));
  Check('unknown kind', Greeted([2, 0, 0, 0, 0]));
  Check('short length', Greeted([0, 0, 0]));
  Check('short body', Greeted([0, 0, 0, 0, 4, 1, 2]));
  Check('at the limit', Greeted([0, 0, 0, 0, 4, 1, 2, 3, 4, 1]), 4);
  Check('over the limit', Greeted([0, 0, 0, 0, 5, 1, 2, 3, 4, 5, 1]), 4);
  Check('a huge length', Greeted([0, $FF, $FF, $FF, $FF]));
  // Nothing after the end of messages is read.
  Check('bytes after the end', Greeted([1, $FF, $FF]));
end.
