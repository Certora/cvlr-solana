//! Models of System Program instructions, applied to cross-program invocations.
//!
//! The Prover replaces a call to the `sol_invoke_signed_rust` syscall with a
//! call to a function of this module when it can determine that the program
//! invoked is the System Program and that the instruction is one of these:
//!
//! | instruction (discriminant) | function |
//! | --- | --- |
//! | `CreateAccount` (0) | [`cvlr_system_program_create_account`] |
//! | `Assign` (1) | [`cvlr_system_program_assign`] |
//! | `Transfer` (2) | [`cvlr_system_program_transfer`] |
//! | `Allocate` (8) | [`cvlr_system_program_allocate`] |
//!
//! Every `invoke*` function of the Solana SDK ends in that syscall. The
//! substitution needs them to be inlined, and needs no Prover option. A program
//! gets it by depending on this crate. Any other call to the syscall changes no
//! account.
//!
//! These functions of the SDK must be inlined too, and not summarized. Otherwise the
//! effect of a model can be missing:
//!
//! * `AccountInfo::assign`;
//! * `AccountInfo::resize`, or `AccountInfo::realloc` on SDK 2.x and 1.18;
//! * `AccountInfo::original_data_len`.
//!
//! A program built for Solana that refers to this crate exports the functions of this
//! module, and they call a function that only the Prover defines. So refer to the
//! crate only in a build for verification, for example with an optional dependency
//! that a `certora` feature enables.
//!
//! The Prover finds these functions by their symbol names, and they have the
//! signature of the syscall. Its choice of a function is a guess: the program and
//! the instruction can differ on some paths. So each function checks both, and
//! changes no account if they are not its own.
//!
//! A rule about the new owner of an account needs the Prover option
//! `-solanaTACSoundSignedMath true`. Without it the Prover represents a constant
//! 8-byte word with the top bit set as a negative number, and can take two equal keys
//! that have such a word for different ones. The result of the rule can be wrong then.
//!
//! `invoke` and `invoke_signed` loop over the accounts, so `loop_iter` must be large
//! enough for them.
//!
//! # What the models leave out
//!
//! A model succeeds in some cases where the System Program fails, because it
//! does not check that:
//!
//! * the accounts sign, directly or through signer seeds;
//! * the accounts are writable;
//! * the System Program is among the accounts passed;
//! * the data of an account passed to `Assign` is all zeros.
//!
//! If an invocation fails for several reasons, the error can be for another of them
//! than on chain.
//!
//! On chain, a failed invocation aborts the transaction. Here the caller
//! receives an error, and what it changed before the call stays changed.
//!
//! # Safety
//!
//! The arguments of each function must be valid for the `sol_invoke_signed_rust`
//! syscall:
//!
//! * `instruction` points to a `StableInstruction`, whose buffers are valid for reads;
//! * `account_infos` points to `account_infos_len` valid `AccountInfo`s. It is aligned
//!   and not null even if there are none.
//!
//! `CreateAccount`, `Assign` and `Allocate` also need each `AccountInfo` to point into
//! memory with the layout in which the runtime passes accounts to a program: they
//! write to its `owner`, and to its data's length and the padding after the data.
//! [`cvlr_deserialize_nondet_accounts`](crate::cvlr_deserialize_nondet_accounts)
//! gives such accounts.

// The steps of a model are not inlined, so that the compiler can keep the accounts
// in registers. An `&AccountInfo` found by key points to one of several accounts,
// and the Prover's pointer analysis fails if such a pointer is stored in the stack.

use core::{
    hint::black_box,
    mem::{size_of, transmute},
    slice,
};
use cvlr_nondet::nondet;
use solana_program::{
    account_info::AccountInfo,
    program_error::{
        ProgramError, ACCOUNT_BORROW_FAILED, ARITHMETIC_OVERFLOW, CUSTOM_ZERO,
        INCORRECT_PROGRAM_ID, INVALID_ACCOUNT_DATA_REALLOC, INVALID_ARGUMENT,
        INVALID_INSTRUCTION_DATA, NOT_ENOUGH_ACCOUNT_KEYS,
    },
    pubkey::Pubkey,
};

/// The instruction as the runtime reads it: `solana_program`'s
/// `StableInstruction`.
#[repr(C)]
struct RawInstruction {
    accounts: *const RawAccountMeta,
    accounts_capacity: u64,
    accounts_len: u64,
    data: *const u8,
    data_capacity: u64,
    data_len: u64,
    program_id: Pubkey,
}

#[repr(C)]
struct RawAccountMeta {
    pubkey: Pubkey,
    _is_signer: u8,
    _is_writable: u8,
}

/// A failed instruction, as the value the syscall returns.
struct Failure(u64);

type ModelResult = Result<(), Failure>;

/// The code of `SystemError::AccountAlreadyInUse`, which is zero.
const ACCOUNT_ALREADY_IN_USE: Failure = Failure(CUSTOM_ZERO);
/// The code of `SystemError::ResultWithNegativeLamports`.
const RESULT_WITH_NEGATIVE_LAMPORTS: Failure = Failure(1);
/// The code of `SystemError::InvalidAccountDataLength`.
const INVALID_ACCOUNT_DATA_LENGTH: Failure = Failure(3);

/// `solana_program::system_instruction::MAX_PERMITTED_DATA_LENGTH`.
const MAX_PERMITTED_DATA_LENGTH: u64 = 10 * 1024 * 1024;

const SYSTEM_PROGRAM_ID: Pubkey = Pubkey::new_from_array([0; 32]);

#[inline(always)]
fn is_system_owned(account: &AccountInfo) -> bool {
    account.owner == &SYSTEM_PROGRAM_ID
}

/// The runtime lets only an account's owner debit it, so ownership matters only
/// when lamports move.
#[inline(always)]
fn check_debit(from: &AccountInfo, lamports: u64) -> ModelResult {
    if data_len(from)? != 0 {
        return Err(Failure(INVALID_ARGUMENT));
    }
    if balance(from)? < lamports {
        return Err(RESULT_WITH_NEGATIVE_LAMPORTS);
    }
    if lamports > 0 && !is_system_owned(from) {
        return Err(Failure(INVALID_ARGUMENT));
    }
    Ok(())
}

#[inline(always)]
fn balance(account: &AccountInfo) -> Result<u64, Failure> {
    match account.try_borrow_lamports() {
        Ok(balance) => Ok(**balance),
        Err(_) => Err(Failure(ACCOUNT_BORROW_FAILED)),
    }
}

#[inline(always)]
fn data_len(account: &AccountInfo) -> Result<usize, Failure> {
    match account.try_borrow_data() {
        Ok(data) => Ok(data.len()),
        Err(_) => Err(Failure(ACCOUNT_BORROW_FAILED)),
    }
}

#[inline(always)]
fn set_lamports(account: &AccountInfo, lamports: u64) -> ModelResult {
    match account.try_borrow_mut_lamports() {
        Ok(mut balance) => {
            **balance = lamports;
            Ok(())
        }
        Err(_) => Err(Failure(ACCOUNT_BORROW_FAILED)),
    }
}

/// The balance of an account to which [`set_lamports`] can then write.
#[inline(always)]
fn writable_balance(account: &AccountInfo) -> Result<u64, Failure> {
    match account.try_borrow_mut_lamports() {
        Ok(balance) => Ok(**balance),
        Err(_) => Err(Failure(ACCOUNT_BORROW_FAILED)),
    }
}

/// Changes both balances or neither. `from` and `to` must be different accounts.
#[inline(never)]
fn move_lamports(from: &AccountInfo, to: &AccountInfo, lamports: u64) -> ModelResult {
    let from_after = writable_balance(from)? - lamports;
    let to_after = match writable_balance(to)?.checked_add(lamports) {
        Some(sum) => sum,
        None => return Err(Failure(ARITHMETIC_OVERFLOW)),
    };
    set_lamports(from, from_after)?;
    set_lamports(to, to_after)
}

#[inline(always)]
fn transfer(from: &AccountInfo, to: &AccountInfo, lamports: u64) -> ModelResult {
    check_debit(from, lamports)?;
    if from.key == to.key {
        return Ok(());
    }
    move_lamports(from, to, lamports)
}

/// `realloc` also enforces the runtime's limit on how much an invocation may grow
/// an account, which is lower than [`MAX_PERMITTED_DATA_LENGTH`].
#[inline(never)]
fn allocate(account: &AccountInfo, space: u64) -> ModelResult {
    if data_len(account)? != 0 || !is_system_owned(account) {
        return Err(ACCOUNT_ALREADY_IN_USE);
    }
    if space > MAX_PERMITTED_DATA_LENGTH {
        return Err(INVALID_ACCOUNT_DATA_LENGTH);
    }
    // `resize`, its replacement, needs `solana-program` 2.3.
    #[allow(deprecated)]
    let reallocated = account.realloc(space as usize, true);
    match reallocated {
        Ok(()) => Ok(()),
        Err(ProgramError::AccountBorrowFailed) => Err(Failure(ACCOUNT_BORROW_FAILED)),
        Err(_) => Err(Failure(INVALID_ACCOUNT_DATA_REALLOC)),
    }
}

#[inline(never)]
fn assign(account: &AccountInfo, owner: &Pubkey) -> ModelResult {
    if account.owner == owner {
        return Ok(());
    }
    if !is_system_owned(account) {
        return Err(Failure(INCORRECT_PROGRAM_ID));
    }
    account.assign(owner);
    Ok(())
}

/// The System Program allocates, assigns, then transfers. The transfer's
/// conditions are checked first here, so that a failure changes nothing, unless
/// it is that the caller still borrows the lamports of an account.
#[inline(always)]
fn create_account(
    from: &AccountInfo,
    to: &AccountInfo,
    lamports: u64,
    space: u64,
    owner: &Pubkey,
) -> ModelResult {
    if balance(to)? > 0 {
        return Err(ACCOUNT_ALREADY_IN_USE);
    }
    check_debit(from, lamports)?;
    // The account pays for itself. It has no lamports, so `lamports` is zero here, but
    // an account with data cannot pay.
    if from.key == to.key && space > 0 {
        return Err(Failure(INVALID_ARGUMENT));
    }
    allocate(to, space)?;
    assign(to, owner)?;
    if lamports > 0 {
        move_lamports(from, to, lamports)?;
    }
    Ok(())
}

#[inline(always)]
fn is_small(words: &[u64; 4]) -> bool {
    words[0] <= 0xff && words[1] <= 0xff && words[2] <= 0xff && words[3] <= 0xff
}

/// The little-endian word at `bytes`, loaded one byte at a time.
///
/// Without `-solanaTACSoundSignedMath` the Prover represents a constant word with
/// the top bit set as a negative 256-bit number, and tells it apart from the same
/// word put together from its bytes. Adding the constant `i64::MIN` for the bit
/// makes the two equal, at the price of a word from `nondet::<u64>()`, which is
/// represented as a positive number. `black_box` keeps the compiler from turning this into
/// shifts, for which that representation is wrong.
///
/// The loads are volatile so that the compiler does not merge them. There is no
/// iterator because the Prover does not inline functions of `core`: a call to one
/// that the compiler left would make all memory unknown.
///
/// # Safety
/// `bytes` must be valid for reads of 8 bytes.
#[inline(always)]
unsafe fn word_from_bytes(bytes: *const u8) -> u64 {
    let top_byte = bytes.add(7).read_volatile();
    let word = bytes.read_volatile() as u64
        | (bytes.add(1).read_volatile() as u64) << 8
        | (bytes.add(2).read_volatile() as u64) << 16
        | (bytes.add(3).read_volatile() as u64) << 24
        | (bytes.add(4).read_volatile() as u64) << 32
        | (bytes.add(5).read_volatile() as u64) << 40
        | (bytes.add(6).read_volatile() as u64) << 48
        | ((top_byte & 0x7f) as u64) << 56;
    if top_byte as u64 > black_box(0x7f) {
        word.wrapping_add(black_box(i64::MIN as u64))
    } else {
        word
    }
}

#[inline(always)]
fn pubkey_from_words(words: [u64; 4]) -> Pubkey {
    // Both types are 32 bytes for which every bit pattern is valid.
    unsafe { transmute(words) }
}

/// The `Pubkey` at `bytes`, in the data of an instruction.
///
/// The SDK writes a key one byte at a time. In the Prover's memory an address maps
/// to a value of any width, so a load of a word returns what was written at its
/// first byte. That is the whole word if the SDK copied the key from memory that
/// holds words, and only the first byte if the bytes of the key were known. In the
/// second case no word is above `0xff`, and the key is put together from its
/// bytes. To a CPU the two are the same.
///
/// # Safety
/// `bytes` must be valid for reads of 32 bytes.
#[inline(never)]
unsafe fn load_pubkey(bytes: *const u8) -> Pubkey {
    let words = bytes.cast::<[u64; 4]>().read_unaligned();
    let key = if is_small(&words) {
        [
            word_from_bytes(bytes),
            word_from_bytes(bytes.add(8)),
            word_from_bytes(bytes.add(16)),
            word_from_bytes(bytes.add(24)),
        ]
    } else {
        words
    };
    pubkey_from_words(key)
}

/// Assumes that `owner` has a little-endian 8-byte word above `0xff`.
///
/// Call it in a rule on an arbitrary key that the program passes to
/// `CreateAccount` or `Assign` as the new owner. Without it the Prover may report
/// a wrong owner for a key such as the System Program's, whose words are all
/// zero, when that key comes from [`cvlr_nondet_pubkey`](crate::cvlr_nondet_pubkey)
/// or from an account. A constant owner does not need it.
///
/// It excludes the all-zero key and 2^32 - 1 others out of 2^256. A rule about
/// an account that is given back to the System Program must not use it.
#[inline(always)]
pub fn cvlr_assume_owner_is_not_small(owner: &Pubkey) {
    let words = unsafe { (owner as *const Pubkey).cast::<[u64; 4]>().read_unaligned() };
    cvlr_asserts::cvlr_assume!(!is_small(&words));
}

/// An invocation: the instruction, and the accounts its caller passed.
struct Invocation<'a, 'info> {
    instruction: &'a RawInstruction,
    account_infos: &'a [AccountInfo<'info>],
}

impl<'a, 'info> Invocation<'a, 'info> {
    #[inline(always)]
    fn is_system_instruction(&self, discriminant: u32) -> bool {
        self.instruction.program_id == SYSTEM_PROGRAM_ID
            && matches!(unsafe { self.data_at::<u32>(0) }, Ok(actual) if actual == discriminant)
    }

    /// The account that the instruction lists at `index`. The runtime looks it up
    /// by key, so the caller may pass the accounts in any order.
    #[inline(always)]
    fn account(&self, index: u64) -> Result<&'a AccountInfo<'info>, Failure> {
        if index >= self.instruction.accounts_len {
            return Err(Failure(NOT_ENOUGH_ACCOUNT_KEYS));
        }
        let meta = unsafe { &*self.instruction.accounts.add(index as usize) };
        for account in self.account_infos {
            if account.key == &meta.pubkey {
                return Ok(account);
            }
        }
        Err(Failure(NOT_ENOUGH_ACCOUNT_KEYS))
    }

    /// The `T` at `offset` in the instruction's data.
    ///
    /// # Safety
    /// Every bit pattern must be a valid `T`.
    #[inline(always)]
    unsafe fn data_at<T>(&self, offset: usize) -> Result<T, Failure> {
        if self.instruction.data_len < (offset + size_of::<T>()) as u64 {
            return Err(Failure(INVALID_INSTRUCTION_DATA));
        }
        Ok(self
            .instruction
            .data
            .add(offset)
            .cast::<T>()
            .read_unaligned())
    }

    /// The `Pubkey` at `offset` in the instruction's data.
    #[inline(always)]
    fn pubkey_at(&self, offset: usize) -> Result<Pubkey, Failure> {
        if self.instruction.data_len < (offset + size_of::<Pubkey>()) as u64 {
            return Err(Failure(INVALID_INSTRUCTION_DATA));
        }
        Ok(unsafe { load_pubkey(self.instruction.data.add(offset)) })
    }
}

#[inline(always)]
unsafe fn run(
    instruction: *const u8,
    account_infos: *const AccountInfo,
    account_infos_len: u64,
    discriminant: u32,
    model: impl FnOnce(Invocation) -> ModelResult,
) -> u64 {
    let invocation = Invocation {
        instruction: &*instruction.cast::<RawInstruction>(),
        account_infos: slice::from_raw_parts(account_infos, account_infos_len as usize),
    };
    if !invocation.is_system_instruction(discriminant) {
        return nondet();
    }
    match model(invocation) {
        Ok(()) => 0,
        Err(Failure(code)) => code,
    }
}

/// Offset of the first field in the data of an instruction. The discriminant,
/// a `u32`, comes before it.
const FIELDS: usize = size_of::<u32>();

const CREATE_ACCOUNT: u32 = 0;
const ASSIGN: u32 = 1;
const TRANSFER: u32 = 2;
const ALLOCATE: u32 = 8;

/// Creates account 1, which must have no lamports, no data and the System Program
/// as its owner, and funds it from account 0.
///
/// # Safety
/// See [the module](self#safety).
#[cfg_attr(target_os = "solana", no_mangle)]
#[inline(never)]
pub unsafe extern "C" fn cvlr_system_program_create_account(
    instruction: *const u8,
    account_infos: *const AccountInfo,
    account_infos_len: u64,
    _signers_seeds: *const u8,
    _signers_seeds_len: u64,
) -> u64 {
    run(
        instruction,
        account_infos,
        account_infos_len,
        CREATE_ACCOUNT,
        |cpi| {
            create_account(
                cpi.account(0)?,
                cpi.account(1)?,
                cpi.data_at(FIELDS)?,
                cpi.data_at(FIELDS + 8)?,
                &cpi.pubkey_at(FIELDS + 16)?,
            )
        },
    )
}

/// Changes the owner of account 0, which must be the System Program unless it
/// already is the new one.
///
/// # Safety
/// See [the module](self#safety).
#[cfg_attr(target_os = "solana", no_mangle)]
#[inline(never)]
pub unsafe extern "C" fn cvlr_system_program_assign(
    instruction: *const u8,
    account_infos: *const AccountInfo,
    account_infos_len: u64,
    _signers_seeds: *const u8,
    _signers_seeds_len: u64,
) -> u64 {
    run(
        instruction,
        account_infos,
        account_infos_len,
        ASSIGN,
        |cpi| assign(cpi.account(0)?, &cpi.pubkey_at(FIELDS)?),
    )
}

/// Moves lamports from account 0, which must have no data, to account 1. A
/// transfer from an account to itself changes nothing.
///
/// # Safety
/// See [the module](self#safety).
#[cfg_attr(target_os = "solana", no_mangle)]
#[inline(never)]
pub unsafe extern "C" fn cvlr_system_program_transfer(
    instruction: *const u8,
    account_infos: *const AccountInfo,
    account_infos_len: u64,
    _signers_seeds: *const u8,
    _signers_seeds_len: u64,
) -> u64 {
    run(
        instruction,
        account_infos,
        account_infos_len,
        TRANSFER,
        |cpi| transfer(cpi.account(0)?, cpi.account(1)?, cpi.data_at(FIELDS)?),
    )
}

/// Gives data to account 0, which must have none and be owned by the System
/// Program.
///
/// # Safety
/// See [the module](self#safety).
#[cfg_attr(target_os = "solana", no_mangle)]
#[inline(never)]
pub unsafe extern "C" fn cvlr_system_program_allocate(
    instruction: *const u8,
    account_infos: *const AccountInfo,
    account_infos_len: u64,
    _signers_seeds: *const u8,
    _signers_seeds_len: u64,
) -> u64 {
    run(
        instruction,
        account_infos,
        account_infos_len,
        ALLOCATE,
        |cpi| allocate(cpi.account(0)?, cpi.data_at(FIELDS)?),
    )
}
