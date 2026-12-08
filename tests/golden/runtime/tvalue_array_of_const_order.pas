program TValueArrayOfConstOrder;

// The elements of an array of const take their values in order (rtti.md 4.1): a later element
// that changes the variables an earlier one reads leaves the earlier element as it was, while the
// TValue of each element is written into the new array after all of them are evaluated. An
// instance freed by a later element was taken with its class before it was freed

procedure Show(const Args: array of const);
var
  I: Integer;
begin
  Write(Length(Args), ':');
  for I := 0 to High(Args) do
    Write(' ', Args[I].ToString);
  WriteLn;
end;

function Bump(var S: string; var I: Integer; var O: TObject): string;
begin
  S := S + '!';
  Inc(I);
  O.Free;
  O := nil;
  Result := S;
end;

type
  TFoo = class
  end;

function Kill(var O: TObject): Integer;
begin
  O.Free;
  O := nil;
  Result := 1;
end;

procedure Run;
var
  S: string;
  I: Integer;
  O: TObject;
begin
  S := 'a';
  I := 1;
  O := TObject.Create;
  Show([S, I, O = nil, Bump(S, I, O), S, I, O = nil]);
  S := 'b';
  Show([S, I, S + S]);
  O := TFoo.Create;
  Show([O, Kill(O), O = nil]);
end;

begin
  Run;
end.
