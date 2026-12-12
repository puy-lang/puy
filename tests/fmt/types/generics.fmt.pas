program Generics;
type
  TPair<TKey, TValue> = record
    Key: TKey;
    Value: TValue;
  end;
  TIndex = TDictionary<string, TArray<Integer>>;
  TBox<T: class, constructor> = class
    function Map<TResult>(const Fn: TFunc<T, TResult>): TBox<TResult>;
  end;
begin
  List := TList<TPair<string, Integer>>.Create;
end.
