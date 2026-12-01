function JsonDepthLimit(Limit: Integer): Integer;
begin
  if Limit <= 0 then
    Exit(512);
  Result := Limit;
end;

function JsonDepthError(Limit: Integer): string;
begin
  Result := 'maximum nesting depth of ' + IntToStr(Limit) + ' exceeded';
end;

// Accept a number one code unit at a time, leaving the next token for the caller.
function TJsonNumberSyntax.Scan(C: Integer): Boolean;
begin
  var Digit := (C >= Ord('0')) and (C <= Ord('9'));
  case FState of
    TState.Start, TState.Sign:
      if C = Ord('0') then
        FState := TState.Zero
      else if Digit then
        FState := TState.Digits
      else if (FState = TState.Start) and (C = Ord('-')) then
        FState := TState.Sign
      else
        Exit(False);
    TState.Zero, TState.Digits:
      if C = Ord('.') then
        FState := TState.Point
      else if (C = Ord('e')) or (C = Ord('E')) then
        FState := TState.Exponent
      else if (FState = TState.Zero) and (Digit or (C = Ord('x')) or (C = Ord('X'))) then
      begin
        FState := TState.Invalid;
        Exit(False);
      end
      else if not Digit then
        Exit(False);
    TState.Point, TState.Fraction:
      if Digit then
        FState := TState.Fraction
      else if (FState = TState.Fraction) and ((C = Ord('e')) or (C = Ord('E'))) then
        FState := TState.Exponent
      else
        Exit(False);
    TState.Exponent, TState.ExponentSign, TState.ExponentDigits:
      if Digit then
        FState := TState.ExponentDigits
      else if (FState = TState.Exponent) and ((C = Ord('+')) or (C = Ord('-'))) then
        FState := TState.ExponentSign
      else
        Exit(False);
    else Exit(False);
  end;
  Result := True;
end;

function TJsonNumberSyntax.Token: TJsonToken;
begin
  case FState of
    TState.Zero, TState.Digits: Result := TJsonToken.Integer;
    TState.Fraction, TState.ExponentDigits: Result := TJsonToken.Float;
    else Result := TJsonToken.None;
  end;
end;

function JsonHexEscape(C: Integer): string;
begin
  Result := '\u' + LowerCase(IntToHex(C, 4));
end;

// Advance past one scalar or isolated surrogate. An empty result means copy the input as-is.
function JsonEscapeAt(const Text: string; var Index: Integer; EscapeNonAscii: Boolean): string;
begin
  var C := Ord(Text[Index]);
  Inc(Index);
  case C of
    34: Exit('\"');
    92: Exit('\\');
    8: Exit('\b');
    9: Exit('\t');
    10: Exit('\n');
    12: Exit('\f');
    13: Exit('\r');
  end;
  if (C >= $D800) and (C <= $DBFF) and (Index <= Length(Text)) then
  begin
    var LowUnit := Ord(Text[Index]);
    if (LowUnit >= $DC00) and (LowUnit <= $DFFF) then
    begin
      Inc(Index);
      if EscapeNonAscii then
        Exit(JsonHexEscape(C) + JsonHexEscape(LowUnit));
      Exit('');
    end;
  end;
  if (C >= $D800) and (C <= $DFFF) then
  begin
    if EscapeNonAscii then
      Exit(JsonHexEscape($FFFD));
    Exit(#$FFFD);
  end;
  if (C < 32) or (EscapeNonAscii and (C >= $7F)) then
    Exit(JsonHexEscape(C));
  Result := '';
end;
