const
  XmlNamespace = 'http://www.w3.org/XML/1998/namespace';
  XmlnsNamespace = 'http://www.w3.org/2000/xmlns/';

function XmlSpace(C: Integer): Boolean;
begin
  Result := C in [9, 10, 13, 32];
end;

function XmlCharacter(C: Integer): Boolean;
begin
  Result := XmlSpace(C) or ((C >= $20) and (C <= $D7FF)) or
      ((C >= $E000) and (C <= $FFFD)) or ((C >= $10000) and (C <= $10FFFF));
end;

function XmlNameStart(C: Integer): Boolean;
begin
  Result := (C = 58) or (C = 95) or ((C >= 65) and (C <= 90)) or
      ((C >= 97) and (C <= 122)) or ((C >= $C0) and (C <= $D6)) or
      ((C >= $D8) and (C <= $F6)) or ((C >= $F8) and (C <= $2FF)) or
      ((C >= $370) and (C <= $37D)) or ((C >= $37F) and (C <= $1FFF)) or
      ((C >= $200C) and (C <= $200D)) or ((C >= $2070) and (C <= $218F)) or
      ((C >= $2C00) and (C <= $2FEF)) or ((C >= $3001) and (C <= $D7FF)) or
      ((C >= $F900) and (C <= $FDCF)) or ((C >= $FDF0) and (C <= $FFFD)) or
      ((C >= $10000) and (C <= $EFFFF));
end;

function XmlNameChar(C: Integer): Boolean;
begin
  Result := XmlNameStart(C) or (C = 45) or (C = 46) or
      ((C >= 48) and (C <= 57)) or (C = $B7) or
      ((C >= $300) and (C <= $36F)) or ((C >= $203F) and (C <= $2040));
end;

function XmlTakeScalar(const S: string; var Index: Integer): Integer;
begin
  if Index > Length(S) then
    Exit(-1);
  Result := Ord(S[Index]);
  Inc(Index);
  if (Result >= $D800) and (Result <= $DBFF) and (Index <= Length(S)) then
  begin
    var Tail := Ord(S[Index]);
    if (Tail >= $DC00) and (Tail <= $DFFF) then
    begin
      Result := $10000 + ((Result - $D800) shl 10) + (Tail - $DC00);
      Inc(Index);
    end;
  end;
end;

procedure XmlAppend(var Text: string; C: Integer);
begin
  if C <= $FFFF then
    Text := Text + string(Chr(C))
  else
  begin
    Dec(C, $10000);
    Text := Text + string(Chr($D800 + (C shr 10))) + string(Chr($DC00 + (C and $3FF)));
  end;
end;

type
  TXmlNameParts = record
    Prefix, Local: string;
    Valid: Boolean;
  end;

function XmlQName(const Name: string): TXmlNameParts;
begin
  Result := Default(TXmlNameParts);
  Result.Local := Name;
  var Index := 1;
  var C := XmlTakeScalar(Name, Index);
  if not XmlNameStart(C) or (C = 58) then
    Exit;
  while Index <= Length(Name) do
  begin
    var Here := Index;
    C := XmlTakeScalar(Name, Index);
    if C = 58 then
    begin
      if Result.Prefix <> '' then
        Exit;
      Result.Prefix := Copy(Name, 1, Here - 1);
      Result.Local := Copy(Name, Index, Length(Name));
      C := XmlTakeScalar(Name, Index);
      if not XmlNameStart(C) or (C = 58) then
        Exit;
    end
    else if not XmlNameChar(C) then
      Exit;
  end;
  Result.Valid := True;
end;

function XmlValidBinding(const Prefix, URI: string): Boolean;
begin
  Result := (Prefix <> 'xmlns') and (URI <> XmlnsNamespace) and
      ((Prefix = 'xml') = (URI = XmlNamespace)) and ((Prefix = '') or (URI <> ''));
end;
