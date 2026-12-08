unit Parse;

// Overloads with the same parameters and different numbers of type parameters declared in the
// interface section, their bodies in either order in the implementation section (generics.md
// 2.3).

interface

function F(const S: string): string; overload;
function F<T>(const S: string): string; overload;

type
  TR = record
    class function G(const S: string): string; overload; static;
    class function G<T>(const S: string): string; overload; static;
  end;

implementation

function F<T>(const S: string): string;
begin
  Result := 'F<T> ' + S;
end;

function F(const S: string): string;
begin
  Result := 'F ' + S;
end;

class function TR.G<T>(const S: string): string;
begin
  Result := 'G<T> ' + S;
end;

class function TR.G(const S: string): string;
begin
  Result := 'G ' + S;
end;

end.
