program BytesStreamsCase;

// Two streams compared part by part with BytesEqual on the buffers of the reads
// (docs/spec/stdlib/Puy.Bytes/README.md 6): the last part is shorter than the buffers, whose rest
// holds different bytes.
uses
  Puy.Bytes, System.Classes, System.SysUtils;

const
  PartSize = 4;

function ReadPart(Stream: TStream; var Buffer: TBytes): Integer;
begin
  Result := 0;
  while Result < Length(Buffer) do
  begin
    var Got := Stream.Read(Buffer, Result, Length(Buffer) - Result);
    if Got = 0 then
      Break;
    Inc(Result, Got);
  end;
end;

function SameStreams(A, B: TStream): Boolean;
begin
  var PartA, PartB: TBytes;
  SetLength(PartA, PartSize);
  SetLength(PartB, PartSize);
  // The rest of the buffers never matters
  PartA[PartSize - 1] := 1;
  repeat
    var Count := ReadPart(A, PartA);
    if (ReadPart(B, PartB) <> Count) or not BytesEqual(PartA, 0, PartB, 0, Count) then
      Exit(False);
  until Count < PartSize;
  Result := True;
end;

procedure Check(const A, B: string);
begin
  var StreamA := TBytesStream.Create(TEncoding.UTF8.GetBytes(A));
  var StreamB := TBytesStream.Create(TEncoding.UTF8.GetBytes(B));
  WriteLn(QuotedStr(A), ' ', QuotedStr(B), ': ', SameStreams(StreamA, StreamB));
end;

begin
  Check('', '');
  Check('abc', 'abc');
  Check('abcdefgh', 'abcdefgh');
  Check('abcdefghi', 'abcdefghi');
  Check('abcdefghi', 'abcdefghj');
  Check('abcdefgh', 'abcdefghi');
  Check('abcd', '');
end.
