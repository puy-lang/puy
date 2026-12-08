{ TCrypto }

class function TCrypto.SecureEquals(const A, B: TBytes): Boolean;
begin
  Result := EqualBytes(A, B);
end;

class function TCrypto.SecureEquals(const A, B: string): Boolean;
begin
  Result := EqualText(A, B);
end;
