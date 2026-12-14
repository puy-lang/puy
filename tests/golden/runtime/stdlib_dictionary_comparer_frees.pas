program StdlibDictionaryComparerFrees;

// A comparer that frees its own dictionary in the middle of a lookup (collections.md 3.2): the
// lookup checks the dictionary again after the comparer ran, so ContainsKey raises
// EAccessViolation before it returns.

uses System.SysUtils, System.Generics.Defaults, System.Generics.Collections;

var
  D: TDictionary<Integer, Integer>;

function MakeDictionary: TDictionary<Integer, Integer>;
begin
  Result := TDictionary<Integer, Integer>.Create(TEqualityComparer<Integer>.Construct(
    function(const Left, Right: Integer): Boolean
    begin
      // Frees the dictionary it compares the keys of, then says the keys are equal
      D.Free;
      Result := True;
    end,
    function(const Value: Integer): Int64
    begin
      Result := Value;
    end));
  Result.Add(1, 10);
end;

begin
  D := MakeDictionary;
  try
    WriteLn(D.ContainsKey(1));
  except
    on E: EAccessViolation do WriteLn(E.ClassName);
  end;
end.
