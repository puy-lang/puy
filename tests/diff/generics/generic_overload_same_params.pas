program GenericOverloadSameParams;

// Overloaded methods with the same parameters told apart by their numbers of type parameters
// (generics.md 2.3, 5.4): a call without type arguments picks the method that is not generic
// (the type parameters cannot be inferred from the arguments), a call with type arguments picks
// the generic method with that number of type parameters. Both orders of declaration, class and
// instance methods of a class and methods of a record, and calls from inside the class (the
// generic one through `Self`: FPC 3.2.2 reads an unqualified `Name<Byte>(2)` as comparisons).
// (Generic routines outside a class are Puy only: golden/runtime.)

type
  TParser = class
    class function Parse(const S: string): Integer; overload; static;
    class function Parse<T>(const S: string): T; overload; static;
    class function Parse<T, U>(const S: string): string; overload; static;
    function Name<T>(Tag: Integer): string; overload;
    function Name(Tag: Integer): string; overload;
    function Both(const S: string): string;
  end;

  TCell = record
    Value: Integer;
    function Show: string; overload;
    function Show<T>: string; overload;
  end;

class function TParser.Parse(const S: string): Integer;
begin
  Result := Length(S);
end;

class function TParser.Parse<T>(const S: string): T;
begin
  Result := Default(T);
end;

class function TParser.Parse<T, U>(const S: string): string;
begin
  Result := 'two ' + S;
end;

function TParser.Name(Tag: Integer): string;
begin
  Result := 'plain';
end;

function TParser.Name<T>(Tag: Integer): string;
begin
  Result := 'generic';
end;

function TParser.Both(const S: string): string;
var
  A, B: string;
begin
  A := Name(1);
  B := Self.Name<Byte>(2);
  Result := A + ' ' + B + ' ' + S;
end;

function TCell.Show: string;
begin
  Result := 'cell';
end;

function TCell.Show<T>: string;
begin
  Result := 'cell<T>';
end;

var
  P: TParser;
  C: TCell;
begin
  P := TParser.Create;
  C.Value := 1;
  WriteLn(TParser.Parse('abc'));
  WriteLn(TParser.Parse<Integer>('abc'));
  WriteLn('[', TParser.Parse<string>('abc'), ']');
  WriteLn(TParser.Parse<Integer, string>('abc'));
  WriteLn(P.Name(1));
  WriteLn(P.Name<Integer>(1));
  WriteLn(P.Both('x'));
  WriteLn(C.Show);
  WriteLn(C.Show<Integer>);
  P.Free;
end.
