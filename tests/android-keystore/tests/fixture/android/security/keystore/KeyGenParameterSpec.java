package android.security.keystore;
import java.security.spec.AlgorithmParameterSpec;
import java.security.spec.ECGenParameterSpec;
// JVM contract fixture, not an Android Keystore implementation or acceptance test.
public final class KeyGenParameterSpec implements AlgorithmParameterSpec {
  public final String alias;
  private KeyGenParameterSpec(String alias) { this.alias = alias; }
  public static final class Builder {
    private final String alias;
    public Builder(String alias, int purposes) {
      if (purposes != 12) throw new IllegalArgumentException("purposes");
      this.alias = alias;
    }
    public Builder setAlgorithmParameterSpec(AlgorithmParameterSpec spec) {
      if (!(spec instanceof ECGenParameterSpec) || !((ECGenParameterSpec) spec).getName().equals("secp256r1")) throw new IllegalArgumentException("curve");
      return this;
    }
    public Builder setDigests(String... digests) {
      if (digests.length != 1 || !digests[0].equals("SHA-256")) throw new IllegalArgumentException("digest");
      return this;
    }
    public Builder setUserAuthenticationRequired(boolean required) {
      if (required) throw new IllegalArgumentException("interactive authentication");
      return this;
    }
    public KeyGenParameterSpec build() { return new KeyGenParameterSpec(alias); }
  }
}
