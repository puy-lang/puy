// E0735's notes write a routine name without parentheses whose call returns a procedural value
// with the type the called routine has as a value (as E0702 does), not the type of its result.
program OverloadRoutineNameNote;

type
  TH = reference to procedure;

function Make: TH;
begin
  Result := nil;
end;

function Pick: TH; overload;
begin
  Result := nil;
end;

function Pick(X: Integer): TH; overload;
begin
  Result := nil;
end;

function Num: Integer;
begin
  Result := 1;
end;

procedure Two(const H: TH); overload;
begin
end;

procedure Two(const H: TH; N: Integer); overload;
begin
end;

procedure One(const H: TH); overload;
begin
end;

procedure One(const S: string); overload;
begin
end;

begin
  Two(Make);
  Two(Pick);
  One(Num);
end.
