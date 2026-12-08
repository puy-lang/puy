program JsonReaderChunks;

// The tokens, their places and the errors do not depend on where the input is cut: the chunks
// a stream or a text reader is read in (4096 bytes or code units), and the batches the
// tokens are handed over in (1024 tokens).
uses System.Classes, System.SysUtils, System.JSON.Types, System.JSON.Readers;

// Every token with its kind, text, depth, place and path, one line each.
function Tokens(const R: TJsonTextReader): string;
begin
  Result := '';
  try
    while R.Read do
      Result := Result + IntToStr(Ord(R.TokenType)) + ' ' + R.Text + ' ' + IntToStr(R.Depth) +
        ' ' + IntToStr(R.Line) + ':' + IntToStr(R.Column) + ':' + IntToStr(R.Offset) + ' ' +
        R.Path + #10;
    Result := Result + 'end ' + IntToStr(R.Line) + ':' + IntToStr(R.Column) + ':' +
      IntToStr(R.Offset);
  except
    on E: EJSONParseException do
      Result := Result + E.Message + ' @' + IntToStr(E.Offset);
  end;
end;

// Reads S as a string, as UTF-8 from a stream and from a text reader, and prints how the
// readings compare and the last line of the first.
procedure Check(const Name, S: string);
begin
  var FromString := Tokens(TJsonTextReader.Create(S));
  var Bytes := TEncoding.UTF8.GetBytes(S);
  var FromStream := Tokens(TJsonTextReader.Create(TBytesStream.Create(Bytes)));
  var FromText := Tokens(TJsonTextReader.Create(TStreamReader.Create(TBytesStream.Create(Bytes))));
  var Lines := FromString.Split([#10]);
  WriteLn(Name, ': ', Length(Lines) - 1, ' tokens, stream ', FromStream = FromString,
    ', text reader ', FromText = FromString, ', last: ', Lines[High(Lines)]);
end;

begin
  // A character of 2, 3 and 4 bytes, a number and a CR LF at every place around the end of
  // the first chunk, and a string longer than a chunk
  var Same := True;
  for var Pad := 4085 to 4100 do
  begin
    var S := '[' + StringOfChar(' ', Pad) + '"aé€😀b",12345,' + #13#10 + 'true,"' +
      StringOfChar('z', 9000) + '",-0.5e+3]';
    var Expected := Tokens(TJsonTextReader.Create(S));
    var Bytes := TEncoding.UTF8.GetBytes(S);
    Same := Same and (Tokens(TJsonTextReader.Create(TBytesStream.Create(Bytes))) = Expected) and
      (Tokens(TJsonTextReader.Create(TStreamReader.Create(TBytesStream.Create(Bytes)))) =
      Expected);
  end;
  WriteLn('cut values: ', Same);
  Check('cut value', '[' + StringOfChar(' ', 4090) + '"aé€😀b",12345,' + #13#10 + 'true]');

  // Many tokens: the paths and places of tokens past the first batch
  var Many := '{"a~/":[';
  for var I := 0 to 1499 do
  begin
    if I > 0 then
      Many := Many + ',';
    Many := Many + '{"k":[' + IntToStr(I) + ',{"x":true}]}';
  end;
  Check('many tokens', Many + ']}');
  var R := TJsonTextReader.Create(Many + ']}');
  var Count := 0;
  while R.Read do
  begin
    Inc(Count);
    if (Count mod 1000 = 0) or (R.Text = '1499') then
      WriteLn(Count, ': ', R.Text, ' ', R.Depth, ' ', R.Path, ' @', R.Column);
  end;
  Check('error past a batch', Many + ',]}');
  Check('duplicate past a batch', Many + '],"a~/":1}');

  // Errors past the first chunk
  Check('bad character', '[' + StringOfChar(' ', 5000) + '1 x]');
  var Bad := TEncoding.UTF8.GetBytes('["' + StringOfChar('é', 3000) + '"]');
  Bad[5000] := $FF;
  WriteLn('invalid UTF-8: ', Tokens(TJsonTextReader.Create(TBytesStream.Create(Bad))));
  var Options := TJSONParseOptions.Default;
  Options.MaxBytes := 4500;
  WriteLn('limit: ', Tokens(TJsonTextReader.Create(TBytesStream.Create(Bad), Options)));
end.
