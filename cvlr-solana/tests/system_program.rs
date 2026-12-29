//! Runs the System Program models on instructions that the SDK builds.

// `solana-program` 2.2 deprecates its `system_instruction`.
#![allow(deprecated)]

use cvlr_solana::system_program::*;
use solana_program::{
    account_info::AccountInfo, entrypoint::MAX_PERMITTED_DATA_INCREASE, instruction::Instruction,
    program_error::ProgramError, pubkey::Pubkey,
    stable_layout::stable_instruction::StableInstruction, system_instruction,
};

type Model = unsafe extern "C" fn(*const u8, *const AccountInfo, u64, *const u8, u64) -> u64;

const SYSTEM_PROGRAM: Pubkey = Pubkey::new_from_array([0; 32]);
const HIGH_BITS: Pubkey = Pubkey::new_from_array([0xf7; 32]);

/// The key whose little-endian words are 1, 2, 3 and 4.
fn small_words() -> Pubkey {
    let mut bytes = [0; 32];
    for word in 0..4 {
        bytes[word * 8] = word as u8 + 1;
    }
    Pubkey::new_from_array(bytes)
}

/// An account in the layout in which the runtime passes it to a program. The
/// padding after the data is not zero.
#[repr(C)]
struct Account {
    header: [u8; 4],
    original_data_len: u32,
    key: Pubkey,
    owner: Pubkey,
    lamports: u64,
    data_len: u64,
    data: [u8; MAX_PERMITTED_DATA_INCREASE],
}

fn account(key: u8, owner: Pubkey, lamports: u64, data_len: usize) -> AccountInfo<'static> {
    let account = Box::leak(Box::new(Account {
        header: [0; 4],
        original_data_len: data_len as u32,
        key: Pubkey::new_from_array([key; 32]),
        owner,
        lamports,
        data_len: data_len as u64,
        data: [0xaa; MAX_PERMITTED_DATA_INCREASE],
    }));
    AccountInfo::new(
        &account.key,
        true,
        true,
        &mut account.lamports,
        &mut account.data[..data_len],
        &account.owner,
        false,
        0,
    )
}

fn wallet(key: u8, lamports: u64) -> AccountInfo<'static> {
    account(key, SYSTEM_PROGRAM, lamports, 0)
}

fn call(model: Model, instruction: Instruction, accounts: &[AccountInfo]) -> u64 {
    let instruction = StableInstruction::from(instruction);
    let no_seeds: &[&[&[u8]]] = &[];
    unsafe {
        model(
            &instruction as *const StableInstruction as *const u8,
            accounts.as_ptr(),
            accounts.len() as u64,
            no_seeds.as_ptr() as *const u8,
            0,
        )
    }
}

fn code(error: ProgramError) -> u64 {
    error.into()
}

/// The owner, read anew: the models write to it through the shared reference.
fn owner(account: &AccountInfo) -> Pubkey {
    unsafe { std::ptr::read_volatile(std::hint::black_box(account.owner)) }
}

#[test]
fn transfer_moves_lamports_whatever_the_order_of_the_accounts() {
    let (from, to) = (wallet(1, 10), account(2, HIGH_BITS, 5, 3));
    let instruction = || system_instruction::transfer(from.key, to.key, 4);
    let model = cvlr_system_program_transfer;
    assert_eq!(call(model, instruction(), &[from.clone(), to.clone()]), 0);
    assert_eq!((from.lamports(), to.lamports()), (6, 9));
    assert_eq!(call(model, instruction(), &[to.clone(), from.clone()]), 0);
    assert_eq!((from.lamports(), to.lamports()), (2, 13));
}

#[test]
fn transfer_to_itself_changes_nothing() {
    let from = wallet(1, u64::MAX);
    let instruction = system_instruction::transfer(from.key, from.key, 4);
    assert_eq!(
        call(cvlr_system_program_transfer, instruction, &[from.clone()]),
        0
    );
    assert_eq!(from.lamports(), u64::MAX);
}

#[test]
fn failed_transfer_changes_nothing() {
    type Info = AccountInfo<'static>;
    let check = |from: Info, to: Info, lamports: u64, expected: u64| {
        let before = (from.lamports(), to.lamports());
        let instruction = system_instruction::transfer(from.key, to.key, lamports);
        let accounts = [from.clone(), to.clone()];
        assert_eq!(
            call(cvlr_system_program_transfer, instruction, &accounts),
            expected
        );
        assert_eq!((from.lamports(), to.lamports()), before);
    };
    let invalid = code(ProgramError::InvalidArgument);
    check(wallet(1, 3), wallet(2, 0), 4, 1);
    check(account(1, SYSTEM_PROGRAM, 9, 1), wallet(2, 0), 4, invalid);
    check(account(1, HIGH_BITS, 9, 0), wallet(2, 0), 4, invalid);
    let overflow = code(ProgramError::ArithmeticOverflow);
    check(wallet(1, 9), wallet(2, u64::MAX), 4, overflow);
}

#[test]
fn transfer_to_a_borrowed_account_changes_nothing() {
    let (from, to) = (wallet(1, 10), wallet(2, 5));
    let instruction = system_instruction::transfer(from.key, to.key, 4);
    let borrowed = to.try_borrow_lamports().unwrap();
    assert_eq!(
        call(
            cvlr_system_program_transfer,
            instruction,
            &[from.clone(), to.clone()]
        ),
        code(ProgramError::AccountBorrowFailed)
    );
    assert_eq!((from.lamports(), **borrowed), (10, 5));
}

#[test]
fn create_account_sets_owner_data_and_lamports() {
    for new_owner in [HIGH_BITS, small_words(), SYSTEM_PROGRAM] {
        let (from, to) = (wallet(1, 10), wallet(2, 0));
        let instruction = system_instruction::create_account(from.key, to.key, 7, 100, &new_owner);
        let accounts = [from.clone(), to.clone()];
        assert_eq!(
            call(cvlr_system_program_create_account, instruction, &accounts),
            0
        );
        assert_eq!((from.lamports(), to.lamports()), (3, 7));
        assert_eq!(owner(&to), new_owner);
        assert_eq!(**to.try_borrow_data().unwrap(), [0; 100]);
    }
}

#[test]
fn create_account_needs_an_unused_account() {
    let in_use = [
        wallet(2, 1),
        account(2, SYSTEM_PROGRAM, 0, 1),
        account(2, HIGH_BITS, 0, 0),
    ];
    for to in in_use {
        let from = wallet(1, 10);
        let instruction = system_instruction::create_account(from.key, to.key, 7, 100, &HIGH_BITS);
        let accounts = [from.clone(), to.clone()];
        assert_eq!(
            call(cvlr_system_program_create_account, instruction, &accounts),
            code(ProgramError::Custom(0))
        );
        assert_eq!(from.lamports(), 10);
    }
}

#[test]
fn create_account_cannot_pay_for_itself() {
    let create = |lamports, space| {
        let account = wallet(1, 0);
        let instruction = system_instruction::create_account(
            account.key,
            account.key,
            lamports,
            space,
            &HIGH_BITS,
        );
        call(cvlr_system_program_create_account, instruction, &[account])
    };
    assert_eq!(create(0, 0), 0);
    assert_eq!(create(0, 1), code(ProgramError::InvalidArgument));
    assert_eq!(create(1, 0), 1);
}

#[test]
fn allocate_adds_zeros_up_to_the_limit_of_an_invocation() {
    let limit = MAX_PERMITTED_DATA_INCREASE as u64;
    let allocate = |space| {
        let account = wallet(1, 0);
        let instruction = system_instruction::allocate(account.key, space);
        let result = call(
            cvlr_system_program_allocate,
            instruction,
            &[account.clone()],
        );
        let data = account.try_borrow_data().unwrap().to_vec();
        (result, data)
    };
    assert_eq!(allocate(limit), (0, vec![0; limit as usize]));
    assert_eq!(
        allocate(limit + 1),
        (code(ProgramError::InvalidRealloc), vec![])
    );
    assert_eq!(allocate(10 * 1024 * 1024 + 1), (3, vec![]));
}

#[test]
fn assign_needs_the_system_program_or_the_new_owner_as_owner() {
    let assign = |old_owner, new_owner| {
        let account = account(1, old_owner, 0, 0);
        let instruction = system_instruction::assign(account.key, &new_owner);
        let result = call(cvlr_system_program_assign, instruction, &[account.clone()]);
        (result, owner(&account))
    };
    let refused = code(ProgramError::IncorrectProgramId);
    assert_eq!(assign(SYSTEM_PROGRAM, HIGH_BITS), (0, HIGH_BITS));
    assert_eq!(assign(SYSTEM_PROGRAM, small_words()), (0, small_words()));
    assert_eq!(assign(HIGH_BITS, HIGH_BITS), (0, HIGH_BITS));
    assert_eq!(assign(HIGH_BITS, small_words()), (refused, HIGH_BITS));
}

#[test]
fn another_instruction_or_program_changes_nothing() {
    let (from, to) = (wallet(1, 10), wallet(2, 5));
    let accounts = [from.clone(), to.clone()];
    let transfer = system_instruction::transfer(from.key, to.key, 4);
    call(cvlr_system_program_assign, transfer.clone(), &accounts);
    call(cvlr_system_program_allocate, transfer.clone(), &accounts);
    call(
        cvlr_system_program_create_account,
        transfer.clone(),
        &accounts,
    );
    let other_program = Instruction {
        program_id: HIGH_BITS,
        ..transfer
    };
    call(cvlr_system_program_transfer, other_program, &accounts);
    assert_eq!((from.lamports(), to.lamports()), (10, 5));
    assert_eq!((from.data_len(), owner(&from)), (0, SYSTEM_PROGRAM));
}

#[test]
fn incomplete_instruction_fails() {
    let (from, to) = (wallet(1, 10), wallet(2, 5));
    let transfer = system_instruction::transfer(from.key, to.key, 4);
    let model = cvlr_system_program_transfer;
    let missing = code(ProgramError::NotEnoughAccountKeys);
    assert_eq!(call(model, transfer.clone(), &[from.clone()]), missing);
    assert_eq!(call(model, transfer.clone(), &[]), missing);
    let mut truncated = transfer;
    truncated.data.pop();
    assert_eq!(
        call(model, truncated, &[from, to]),
        code(ProgramError::InvalidInstructionData)
    );
}
