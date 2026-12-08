program GenericOverloadSameParamsRoutines;

// Overloaded routines with the same parameters told apart by their numbers of type parameters
// (generics.md 2.3, 5.4; semantics.md 4.7): `F(S)` picks the routine that is not generic, since
// the type parameters of the others cannot be inferred, and `F<…>(S)` the generic routine with
// that number of type parameters. Both orders of declaration, forward declarations completed by
// the body with the same number of type parameters, and an unqualified call of a generic method
// inside its class beside a method that is not generic.

function F(const S: string): string; overload;
begin
  Result := 'F ' + S;
end;

function F<T>(const S: string): string; overload;
begin
  Result := 'F<T> ' + S;
end;

function F<T1, T2>(const S: string): string; overload;
begin
  Result := 'F<T1, T2> ' + S;
end;

function G<T>(const S: string): T; overload;
begin
  Result := Default(T);
end;

function G(const S: string): Integer; overload;
begin
  Result := Length(S);
end;

procedure P<T>; overload; forward;
procedure P; overload; forward;

procedure P;
begin
  WriteLn('P');
end;

procedure P<T>;
begin
  WriteLn('P<T>');
end;

type
  TParser = class
    function Name(Tag: Integer): string; overload;
    function Name<T>(Tag: Integer): string; overload;
    function Both: string;
  end;

function TParser.Name(Tag: Integer): string;
begin
  Result := 'plain';
end;

function TParser.Name<T>(Tag: Integer): string;
begin
  Result := 'generic';
end;

function TParser.Both: string;
begin
  Result := Name(1) + ' ' + Name<Byte>(2);
end;

begin
  WriteLn(F('a'));
  WriteLn(F<Integer>('b'));
  WriteLn(F<Integer, string>('c'));
  WriteLn(G('abc'));
  WriteLn(G<Integer>('abc'));
  WriteLn('[', G<string>('abc'), ']');
  P;
  P<Integer>;
  var O := TParser.Create;
  WriteLn(O.Both);
  O.Free;
end.
