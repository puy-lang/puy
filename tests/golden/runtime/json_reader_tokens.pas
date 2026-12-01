program JsonReaderTokens;

// The pull reader reports typed tokens, UTF-16 positions, and escaped JSON Pointer paths.
uses System.SysUtils, System.JSON.Types, System.JSON.Readers;

procedure Show(const R: TJsonTextReader);
begin
  var V := R.Value;
  WriteLn(IntToStr(Ord(R.TokenType)), '|', R.Depth, '|', R.Path, '|', R.Text, '|', V.ToString,
    '|', R.Line, ':', R.Column, ':', R.Offset);
end;

procedure LargeNumbers;
begin
  var R := TJsonTextReader.Create('[-0,-9223372036854775808,9223372036854775807,' +
    '9223372036854775808,18446744073709551615,18446744073709551616,-9223372036854775809,' +
    '1E+2,0.10,1e400,1e-400]');
  while R.Read do
    if (R.TokenType = TJsonToken.Integer) or (R.TokenType = TJsonToken.Float) then
    begin
      Write(R.Text, ': ');
      try
        var V := R.Value;
        WriteLn(V.IsType<Int64>, ' ', V.IsType<UInt64>, ' ', V.IsType<Double>, ' ', V.ToString);
      except
        on E: EJSONException do
          WriteLn(E.ClassName, ': ', E.Message);
      end;
    end;
  var LongText := '1.' + StringOfChar('0', 10000) + '1';
  R := TJsonTextReader.Create(LongText);
  WriteLn(R.Read, ' ', Length(R.Text), ' ', R.Value.AsExtended = 1.0, ' ', R.Read);
end;

procedure UnicodeStrings;
begin
  var Options := TJSONParseOptions.Default;
  var R := TJsonTextReader.Create('["\uD83d\uDe00","\uD800","\uDC00","' +
    #$D800 + 'x","' + #$D83D#$DE00 + '","\"\\\/\b\f\n\r\t\u0000"]');
  while R.Read do
    if R.TokenType = TJsonToken.&String then
    begin
      var Text := R.Text;
      for var I := 1 to Length(Text) do
      begin
        if I > 1 then
          Write(' ');
        Write(IntToHex(Ord(Text[I]), 4));
      end;
      WriteLn;
    end;

  Options.StrictUnicode := True;
  R := TJsonTextReader.Create('"\uD83D\uDE00"', Options);
  WriteLn(R.Read, ' ', R.Value.IsType<string>, ' ', R.Value.AsString = '😀');
  try
    R := TJsonTextReader.Create('["' + #$DC00 + '"]', Options);
    R.Read;
    R.Read;
  except
    on E: EJSONParseException do
      WriteLn(E.Message);
  end;
end;

procedure SkipAndDuplicates;
begin
  var R := TJsonTextReader.Create('{"skip":[{"inner":[0]},false],"keep":true}');
  R.Skip;
  R.Read;
  R.Read;
  R.Skip;
  Show(R);
  R.Read;
  R.Skip;
  Show(R);
  R.Skip;
  Show(R);
  R.Read;
  Show(R);
  WriteLn(R.Read, ' ', R.Read);

  var Options := TJSONParseOptions.Default;
  Options.DuplicateKeys := TJSONDuplicateKeys.dkLastWins;
  R := TJsonTextReader.Create('{"a":1,"\u0061":2}', Options);
  while R.Read do
    if R.TokenType = TJsonToken.Integer then
      WriteLn(R.Path, '=', R.Text);
  R := TJsonTextReader.Create('{"a":{"a":1},"A":2}');
  while R.Read do
    if R.TokenType = TJsonToken.Integer then
      WriteLn(R.Path, '=', R.Text);
end;

begin
  var R := TJsonTextReader.Create(#$FEFF'{'#13#10'"~/":["é",true,false,null,{},[]]}'#13);
  Show(R);
  while R.Read do
    Show(R);
  Show(R);
  LargeNumbers;
  UnicodeStrings;
  SkipAndDuplicates;
end.
