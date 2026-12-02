package fixture;
import android.security.keystore.KeyGenParameterSpec;
import java.io.*;
import java.math.BigInteger;
import java.security.*;
import java.security.interfaces.ECPrivateKey;
import java.security.spec.*;
import java.security.cert.Certificate;
import java.util.*;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.atomic.AtomicInteger;

public final class ProviderFixture extends Provider {
  private static final Map<String, KeyPair> KEYS = new ConcurrentHashMap<>();
  private static final Set<String> CORRUPT = ConcurrentHashMap.newKeySet();
  private static final AtomicInteger CREATES = new AtomicInteger();
  private static volatile boolean failLoad;
  private static volatile int keyMode;
  private static volatile int signError;
  private static volatile String lastAlias;
  public ProviderFixture() {
    super("AndroidKeyStore", "1.0", "Test-only JVM boundary fixture; not Android qualification");
    put("KeyStore.AndroidKeyStore", Store.class.getName());
    put("KeyPairGenerator.EC", Generator.class.getName());
    put("Signature.SHA256withECDSA", Signing.class.getName());
  }
  public static void install() { Security.insertProviderAt(new ProviderFixture(), 1); }
  public static void setFailLoad(boolean value) { failLoad = value; }
  public static void setKeyMode(int value) { keyMode = value; }
  public static void setSignError(int value) { signError = value; }
  public static int aliasLength() { return lastAlias.length(); }
  public static void seedCopies(int count) {
    KeyPair pair = KEYS.get(lastAlias);
    String prefix = lastAlias.substring(0, lastAlias.length() - 64);
    for (int i = 0; i < count; i++) KEYS.put(prefix + String.format("%064x", i), pair);
  }
  public static int creations() { return CREATES.get(); }
  public static void corruptLast() { CORRUPT.add(lastAlias); }
  public static final class Generator extends KeyPairGeneratorSpi {
    private String alias;
    public void initialize(int size, SecureRandom random) { throw new UnsupportedOperationException(); }
    public void initialize(AlgorithmParameterSpec spec, SecureRandom random) { alias = ((KeyGenParameterSpec) spec).alias; }
    public KeyPair generateKeyPair() {
      try {
        KeyPairGenerator generator = KeyPairGenerator.getInstance("EC", "SunEC");
        generator.initialize(new ECGenParameterSpec("secp256r1"));
        KeyPair pair = generator.generateKeyPair();
        // Match Android's overwrite behavior: the adapter must prevent it.
        KEYS.put(alias, pair); lastAlias = alias; CREATES.incrementAndGet(); return pair;
      } catch (GeneralSecurityException e) { throw new IllegalStateException(e); }
    }
  }
  private static final class Handle implements PrivateKey {
    private final PrivateKey key;
    Handle(PrivateKey key) { this.key = key; }
    public String getAlgorithm() { return "EC"; }
    public String getFormat() { return null; }
    public byte[] getEncoded() { return keyMode == 1 ? key.getEncoded() : null; }
  }
  private static final class Cert extends Certificate {
    private final PublicKey key;
    Cert(PublicKey key) { super("X.509"); this.key = key; }
    public byte[] getEncoded() { return new byte[0]; }
    public void verify(PublicKey key) { throw new UnsupportedOperationException(); }
    public void verify(PublicKey key, String provider) { throw new UnsupportedOperationException(); }
    public PublicKey getPublicKey() { return key; }
    public String toString() { return "fictional public certificate"; }
  }
  private static final class InvalidPublic implements PublicKey {
    public String getAlgorithm() { return "EC"; }
    public String getFormat() { return "X.509"; }
    public byte[] getEncoded() { return new byte[]{1,2,3}; }
  }
  public static final class Signing extends SignatureSpi {
    private Signature delegate;
    protected void engineInitVerify(PublicKey key) throws InvalidKeyException { throw new InvalidKeyException(); }
    protected void engineInitSign(PrivateKey key) throws InvalidKeyException {
      if (signError == 1) throw new android.security.keystore.KeyPermanentlyInvalidatedException();
      if (signError == 2) throw new InvalidKeyException("temporary fixture failure");
      try {
        delegate = Signature.getInstance("SHA256withECDSA", "SunEC");
        if (!(key instanceof Handle)) throw new InvalidKeyException("foreign fixture key");
        delegate.initSign(((Handle) key).key);
      } catch (NoSuchAlgorithmException | NoSuchProviderException e) { throw new InvalidKeyException(e); }
    }
    protected void engineUpdate(byte b) throws SignatureException { delegate.update(b); }
    protected void engineUpdate(byte[] b, int off, int len) throws SignatureException { delegate.update(b, off, len); }
    protected byte[] engineSign() throws SignatureException {
      if (signError == 3) throw new SignatureException("fixture unavailable");
      return delegate.sign();
    }
    protected boolean engineVerify(byte[] sig) throws SignatureException { throw new SignatureException(); }
    @Deprecated protected void engineSetParameter(String p, Object v) { throw new UnsupportedOperationException(); }
    @Deprecated protected Object engineGetParameter(String p) { throw new UnsupportedOperationException(); }
  }
  public static final class Store extends KeyStoreSpi {
    public Key engineGetKey(String alias, char[] password) {
      if (keyMode == 2) return null;
      if (keyMode == 4) return new javax.crypto.spec.SecretKeySpec(new byte[16], "AES");
      return KEYS.containsKey(alias) ? new Handle(KEYS.get(alias).getPrivate()) : null;
    }
    public Certificate engineGetCertificate(String alias) {
      if (keyMode == 3) return null;
      return KEYS.containsKey(alias) ? new Cert(CORRUPT.contains(alias) ? new InvalidPublic() : KEYS.get(alias).getPublic()) : null;
    }
    public Certificate[] engineGetCertificateChain(String alias) { return new Certificate[]{engineGetCertificate(alias)}; }
    public Date engineGetCreationDate(String alias) { return new Date(); }
    public void engineSetKeyEntry(String a, Key k, char[] p, Certificate[] c) { throw new UnsupportedOperationException(); }
    public void engineSetKeyEntry(String a, byte[] k, Certificate[] c) { throw new UnsupportedOperationException(); }
    public void engineSetCertificateEntry(String a, Certificate c) { throw new UnsupportedOperationException(); }
    public void engineDeleteEntry(String alias) { KEYS.remove(alias); CORRUPT.remove(alias); }
    public Enumeration<String> engineAliases() { return Collections.enumeration(new ArrayList<>(KEYS.keySet())); }
    public boolean engineContainsAlias(String alias) { return KEYS.containsKey(alias); }
    public int engineSize() { return KEYS.size(); }
    public boolean engineIsKeyEntry(String alias) { return engineContainsAlias(alias); }
    public boolean engineIsCertificateEntry(String alias) { return false; }
    public String engineGetCertificateAlias(Certificate cert) { throw new UnsupportedOperationException(); }
    public void engineStore(OutputStream out, char[] password) { throw new UnsupportedOperationException(); }
    public void engineLoad(InputStream in, char[] password) throws IOException { if (failLoad) throw new IOException("fixture unavailable"); }
  }
}
