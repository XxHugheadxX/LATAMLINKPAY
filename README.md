# LATAMLINKPAY
# 💳 LatamLink Pay - Protocolo de Pagos POS Descentralizado

LatamLink Pay es un Smart Contract construido en **Solana** utilizando el framework **Anchor (Rust)**. Su objetivo es proporcionar una infraestructura on-chain robusta para terminales de Punto de Venta (POS) físicos o virtuales.

El protocolo permite procesar un pago, deducir comisiones operativas (POS fee + Gas abstraction) y enrutar el capital restante hasta a 10 billeteras destino de forma atómica (en una sola transacción), gestionando el polvo criptográfico (dust) y optimizando el uso de memoria de la red.

---

## ✨ Características Principales

* **Pagos Fraccionados (Split Routing):** Divide el pago final hasta en 10 billeteras destino diferentes basándose en porcentajes exactos.
* **Comisión Dual:** * `POS Fee`: Enviado directamente al operador del Punto de Venta.
  * `Gas/Platform Fee`: Acumulado en el protocolo para subsidiar transacciones o generar ingresos de plataforma.
* **Liquidación Atómica:** Los fondos nunca se quedan atascados. El dinero entra y se distribuye en la misma fracción de segundo.
* **Protección Anti-Dust:** Barrido automático de decimales sobrantes hacia la bóveda de gas del protocolo.

---

## 🏗️ Arquitectura del Sistema y PDAs

El programa utiliza **Program Derived Addresses (PDAs)** para garantizar que los fondos sean controlados criptográficamente por el propio Smart Contract, sin llaves privadas externas.

1. **`Merchant` (Comercio):** La cuenta principal de estado. Almacena las reglas de negocio (dueño, token aceptado, ID del terminal, destinos, porcentajes y comisiones).
2. **`Vault` (Bóveda Temporal):** Un Token Account (ATA) controlado por el contrato. Recibe el pago limpio y lo distribuye inmediatamente. Su balance siempre vuelve a `0` al final de la instrucción.
3. **`Gas Vault`:** Cuenta recaudadora del protocolo. Almacena el `fee_bps` y el "dust" (decimales sobrantes por redondeo).

---

## 🔬 Deep Dive Técnico (Ingeniería del Smart Contract)

Para garantizar la seguridad y el rendimiento en la Máquina Virtual de Solana (Sealevel), el contrato implementa varias técnicas avanzadas:

### 1. Gestión de Memoria y Prevención de Stack Overflow
Solana tiene un límite estricto de **4096 bytes en el Stack** por instrucción. Al procesar un pago con 10 cuentas destino (`TokenAccount` pesa 165 bytes c/u), más las bóvedas y la cuenta del comercio, se superaría fácilmente este límite.
* **Solución:** Utilizamos `Box<Account<'info, T>>` para los destinos y las bóvedas. Esto indica a Rust que asigne la memoria de estas cuentas en el **Heap** (memoria dinámica), dejando en el Stack solo un puntero de 8 bytes y salvando la transacción del colapso.

### 2. Validaciones de Seguridad Estrictas (`constraints`)
La macro `#[derive(Accounts)]` actúa como el firewall del contrato:
* `constraint = payer_token_account.owner == payer.key()`: Garantiza que quien firma la transacción es el verdadero dueño de los fondos.
* `address = merchant.payment_token_mint`: Evita ataques de suplantación de tokens (ej. un usuario enviando un "FakeUSDC"), forzando a que el token entrante sea exactamente el configurado en la inicialización.

### 3. Matemáticas Seguras (Basis Points y Overflows)
Manejamos los porcentajes en **BPS (Basis Points)**, donde `100 BPS = 1.00%`. 
Para evitar un *Integer Overflow* al calcular comisiones sobre montos grandes:
* Los montos (`u64`) se escalan temporalmente a `u128` antes de la multiplicación.
* Se utilizan métodos seguros (`checked_mul`, `checked_div`, `checked_sub`) que revierten la transacción con un error controlado (`MathOverflow`) en lugar de causar un *panic* en el nodo.

### 4. Firmas Autónomas con CPIs
Para mover los fondos desde el `Vault` hacia los destinos, el contrato realiza un **Cross-Program Invocation (CPI)** hacia el Token Program de Solana. El contrato "falsifica" criptográficamente su firma utilizando las semillas con las que fue creado (`merchant_seeds` + `bump`), actuando como un custodio autónomo inquebrantable.

### 5. Prevención del "Serialization Offset Bug"
En Anchor, enviar strings de longitud variable antes de números enteros fijos puede corromper la deserialización de los argumentos. Por ello, parámetros como `pos_terminal_id` (String) y los `Arrays` se colocan estratégicamente al **final** de las firmas de las funciones en `lib.rs`.

---

## 🧪 Entorno de Pruebas Resiliente (Testing)

El script de pruebas (`script.test.ts`) está diseñado para ser 100% a prueba de fallos de entorno (especialmente en la Devnet de Solana):

1. **Bypass de Faucets:** No depende de `requestAirdrop`. La billetera principal (`owner`) fondea las comisiones de red y la renta de las cuentas del cliente simulado.
2. **Entornos Aislados (`Date.now()`):** Genera un `merchantId` dinámico basado en el timestamp actual. Esto evita colisiones (Error `0x0` o `Account In Use`) con PDAs creados en pruebas anteriores.
3. **Sincronización de Nodos sin `setTimeout`:** En lugar de usar `sleep` o `setTimeout` (que a menudo fallan en entornos web-worker como Solana Playground), utiliza una función `waitForSync()` que escucha a la blockchain y espera a que transcurran 3 bloques reales antes de realizar aserciones de lectura (`fetch` o `getBalance`), eliminando el lag de lectura de la Devnet.

---

## 💻 Integración con el Frontend (React / TypeScript)

Para conectar este contrato a tu aplicación de Punto de Venta, utiliza `@coral-xyz/anchor` y `@solana/web3.js`.

### 1. Obtener las Cuentas del Comercio (PDAs)
Antes de construir la transacción, deriva las direcciones del contrato:

```typescript
import { PublicKey } from "@solana/web3.js";
import * as anchor from "@coral-xyz/anchor";

export const getMerchantPDAs = (programId: PublicKey, owner: PublicKey, merchantId: number) => {
  const idBN = new anchor.BN(merchantId);
  
  const [merchantPDA] = PublicKey.findProgramAddressSync(
    [Buffer.from("merchant"), owner.toBuffer(), idBN.toArrayLike(Buffer, "le", 8)],
    programId
  );
  const [vaultPDA] = PublicKey.findProgramAddressSync(
    [Buffer.from("vault"), merchantPDA.toBuffer()],
    programId
  );
  const [gasVaultPDA] = PublicKey.findProgramAddressSync(
    [Buffer.from("gas_vault"), merchantPDA.toBuffer()],
    programId
  );

  return { merchantPDA, vaultPDA, gasVaultPDA };
};
2. Ejecutar el Pago
Debido a la cantidad de cuentas involucradas (hasta 15 cuentas por transacción), es obligatorio aumentar el límite de cómputo de la red.

TypeScript
import { ComputeBudgetProgram } from "@solana/web3.js";
// ... inicialización de program y provider ...

const processPayment = async (amountUSDC: number, destinationsArray: PublicKey[]) => {
  const amountInSmallestUnit = new anchor.BN(amountUSDC * 1_000_000); // Asumiendo 6 decimales
  
  // Rellenar array de destinos para que siempre sean 10 (requerimiento de Anchor)
  const paddedDestinations = [...destinationsArray];
  while (paddedDestinations.length < 10) {
    paddedDestinations.push(destinationsArray[0]); // Cuenta dummy inofensiva
  }

  // Ampliar Límite de Cómputo a 1 Millón de Unidades
  const modifyComputeUnits = ComputeBudgetProgram.setComputeUnitLimit({ units: 1_000_000 });

  const tx = await program.methods
    .pay(amountInSmallestUnit)
    .accounts({
      payer: wallet.publicKey,
      payerTokenAccount: clientATA,
      merchant: merchantPDA,
      paymentTokenMint: usdcMint,
      posFeeDestination: posFeeATA, // ATA del dueño
      vault: vaultPDA,
      gasVault: gasVaultPDA,
      destination0: paddedDestinations[0],
      destination1: paddedDestinations[1],
      destination2: paddedDestinations[2],
      destination3: paddedDestinations[3],
      destination4: paddedDestinations[4],
      destination5: paddedDestinations[5],
      destination6: paddedDestinations[6],
      destination7: paddedDestinations[7],
      destination8: paddedDestinations[8],
      destination9: paddedDestinations[9],
      tokenProgram: TOKEN_PROGRAM_ID,
    })
    .preInstructions([modifyComputeUnits]) // Inyectar ampliación de cómputo
    .transaction();

  const signature = await sendTransaction(tx, connection);
  await connection.confirmTransaction(signature, 'processed');
  return signature;
};
