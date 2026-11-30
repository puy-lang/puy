type
  TFifo = record
    class procedure Create(const Path: string); static;
    class function OpenReader(const Path: string; Timeout: Integer = -1): TPipeReader; static;
    class function OpenWriter(const Path: string; Timeout: Integer = -1): TPipeWriter; static;
  end;
