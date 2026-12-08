type
  TXmlConvert = class sealed
  public
    class function ToXmlString(const V: TValue): string; static;
    class function AsType<T>(const V: TValue): T; static;
    class function TryAsType<T>(const V: TValue; out Value: T): Boolean; static;
  end;
