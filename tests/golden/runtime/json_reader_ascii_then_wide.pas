program JsonReaderAsciiThenWide;

// A stream of UTF-8 that is ASCII up to some point and not after it: the tokens, places, errors
// and the byte limit are the same as reading the text as a string, wherever the first character
// outside ASCII comes (in the first chunk of 4096 bytes, past it, or cut by the end of a chunk).
uses System.Classes, System.SysUtils, System.JSON, System.JSON.Types, System.JSON.Readers;

// Every token with its kind, text, place and path, one line each.
function Tokens(const R: TJsonTextReader): string;
begin
  Result := '';
  try
    while R.Read do
      Result := Result + IntToStr(Ord(R.TokenType)) + ' ' + R.Text + ' ' + IntToStr(R.Line) +
        ':' + IntToStr(R.Column) + ':' + IntToStr(R.Offset) + ' ' + R.Path + #10;
    Result := Result + 'end ' + IntToStr(R.Line) + ':' + IntToStr(R.Column) + ':' +
      IntToStr(R.Offset);
  except
    on E: EJSONParseException do
      Result := Result + E.Message + ' @' + IntToStr(E.Offset);
  end;
end;

function FromBytes(const Bytes: TBytes): string;
begin
  Result := Tokens(TJsonTextReader.Create(TBytesStream.Create(Bytes)));
end;

function Limited(const Bytes: TBytes; MaxBytes: Int64): string;
begin
  var Options := TJSONParseOptions.Default;
  Options.MaxBytes := MaxBytes;
  Result := Tokens(TJsonTextReader.Create(TBytesStream.Create(Bytes), Options));
end;

function LastLine(const S: string): string;
begin
  var Lines := S.Split([#10]);
  Result := Lines[High(Lines)];
end;

// Reads S as UTF-8 from a stream and from a text reader, compares both with reading it as a
// string, and prints the last line (the end or the error).
procedure Check(const Name, S: string);
begin
  var Expected := Tokens(TJsonTextReader.Create(S));
  var Bytes := TEncoding.UTF8.GetBytes(S);
  var FromText :=
    Tokens(TJsonTextReader.Create(TStreamReader.Create(TBytesStream.Create(Bytes))));
  WriteLn(Name, ': stream ', FromBytes(Bytes) = Expected, ', text reader ', FromText = Expected,
    ', last: ', LastLine(Expected));
end;

begin
  // ASCII tokens over several chunks, then a string of characters of 2, 3 and 4 bytes
  var Ascii: string := '[';
  for var I := 0 to 999 do
    Ascii := Ascii + '{"n":' + IntToStr(I) + '},';
  Check('first past the first chunk', Ascii + '"aé€😀b",' + #13#10 + '{"n":"x"}]');
  Check('first in the first chunk', '["é",' + Copy(Ascii, 2, MaxInt) + 'true]');
  Check('all ASCII', Ascii + 'null]');

  // The first character outside ASCII cut by the end of the first chunk, at every place
  var Same := True;
  for var Pad := 4088 to 4098 do
  begin
    var S := '{' + StringOfChar(' ', Pad) + '"kéy€😀":[1,' + #10 + '"' + StringOfChar('z', 5000) +
      '"]}';
    var Expected := Tokens(TJsonTextReader.Create(S));
    if FromBytes(TEncoding.UTF8.GetBytes(S)) <> Expected then
    begin
      // Name the pad that differs, so that a failure points at the cut
      WriteLn('differs at pad ', Pad);
      Same := False;
    end;
  end;
  WriteLn('cut first characters: ', Same);

  // Errors after the first character outside ASCII: their places count UTF-16 code units
  Check('error after it', Ascii + '"😀", 1 x]');
  Check('bad escape after it', '["é",' + StringOfChar(' ', 6000) + '"\q"]');
  var Bad := TEncoding.UTF8.GetBytes(Ascii + '"é",' + StringOfChar(' ', 100) + '1]');
  Bad[Length(Bad) - 50] := $C3;
  WriteLn('invalid UTF-8 after it: ', LastLine(FromBytes(Bad)));

  // The byte limit counts bytes before and after the first character outside ASCII
  var Data := TEncoding.UTF8.GetBytes(Ascii + '"éé€€"]');
  WriteLn('bytes: ', Length(Data));
  var Limits: TArray<Integer> := [12, 10, 9, 1, 0];
  for var Short in Limits do
    WriteLn('limit ', Length(Data) - Short, ': ', LastLine(Limited(Data, Length(Data) - Short)));

  // The DOM read from bytes
  var Root := TJSONValue.Parse(TEncoding.UTF8.GetBytes(Ascii + '{"ü":"€😀"}]'));
  WriteLn('dom: ', TJSONArray(Root).Count, ' ', TJSONArray(Root)[1000].ToJSON);
end.
