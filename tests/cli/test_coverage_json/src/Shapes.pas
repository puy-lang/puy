// The routines the compiler makes (the equality of TPoint) are not in the report, and what an
// isolate ran is
unit Shapes;

interface

type
  [ValueEquality]
  TPoint = class(TRefObject)
  public
    X, Y: Integer;
  end;

  TPair<K, V> = class(TRefObject)
  public
    Key: K;
    Value: V;
    function Show: string;
    function Unused: K;
  end;

function Same(const A, B: TPoint): Boolean;
function Apply(N: Integer): Integer;
procedure InIsolate;

implementation

uses
  System.SysUtils, Acme.Dep;

function TPair<K, V>.Show: string;
begin
  Result := 'pair';
end;

function TPair<K, V>.Unused: K;
begin
  Result := Key;
end;

function Same(const A, B: TPoint): Boolean;
begin
  Result := A.Equals(B);
end;

function Apply(N: Integer): Integer;
begin
  var Total := 0;
  var Add: TProc<Integer> := procedure(X: Integer)
    begin
      Total := Total + Double(X);
    end;
  for var I := 1 to N do Add(I);
  Result := Total;
end;

procedure InIsolate;
begin
  WriteLn('here');
end;

end.
