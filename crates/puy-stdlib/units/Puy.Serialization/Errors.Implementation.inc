constructor TSerialError.Create(
  const APath: string;
  AKind: TSerialErrorKind;
  const AMessage: string
);
begin
  Path := APath;
  Kind := AKind;
  Message := AMessage;
end;

function TSerialError.ToString: string;
begin
  if Path = '' then
    Result := '(root): ' + Message
  else
    Result := Path + ': ' + Message;
end;

constructor ESerializationError.Create(const AErrors: TArray<TSerialError>; Stopped: Boolean);
begin
  if Length(AErrors) = 0 then
    raise EArgumentException.Create('an ESerializationError needs at least one error');
  var Text := AErrors[0].ToString;
  var Others := Length(AErrors) - 1;
  if Others = 1 then
    Text := Text + ' (and 1 more error)'
  else if Others > 1 then
    Text := Text + ' (and ' + IntToStr(Others) + ' more errors)';
  if Stopped then
    Text := Text + ' (stopped after ' + IntToStr(Length(AErrors)) + ' errors)';
  inherited Create(Text);
  FErrors := AErrors;
end;

// Raises one error.
procedure SerialFail(Kind: TSerialErrorKind; const Path, Message: string);
begin
  raise ESerializationError.Create([TSerialError.Create(Path, Kind, Message)]);
end;

// The value S to put in a message: its first 100 code points, followed by an ellipsis when it
// is longer (as the value in the message of EConvertError).
function SerialShownValue(const S: string): string;
begin
  var Points := 0;
  var I := 1;
  while I <= Length(S) do
  begin
    if Points = 100 then
      Exit(Copy(S, 1, I - 1) + #$2026);
    if (Ord(S[I]) >= $D800) and (Ord(S[I]) <= $DBFF) and (I < Length(S)) and
        (Ord(S[I + 1]) >= $DC00) and (Ord(S[I + 1]) <= $DFFF) then
      Inc(I);
    Inc(I);
    Inc(Points);
  end;
  Result := S;
end;

// A JSON Pointer segment (RFC 6901): ~ as ~0 and / as ~1.
function SerialPointerSegment(const Name: string): string;
begin
  Result := StringReplace(Name, '~', '~0', [TReplaceFlag.rfReplaceAll]);
  Result := StringReplace(Result, '/', '~1', [TReplaceFlag.rfReplaceAll]);
end;
