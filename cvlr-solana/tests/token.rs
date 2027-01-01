//! Runs the SPL Token models on host accounts.

use cvlr_solana::token::spl_close_account;
use solana_account_info::AccountInfo;
use solana_program_error::ProgramError;
use solana_pubkey::Pubkey;

/// A token account with `amount` in the amount field (bytes 64..72 of the
/// 165-byte base layout), or a plain account if `amount` is `None`.
fn account(key: u8, amount: Option<u64>) -> AccountInfo<'static> {
    let key: &'static Pubkey = Box::leak(Box::new(Pubkey::new_from_array([key; 32])));
    let owner: &'static Pubkey = Box::leak(Box::new(Pubkey::new_from_array([9; 32])));
    let lamports: &'static mut u64 = Box::leak(Box::new(1_000_000));
    let data: &'static mut [u8] = match amount {
        Some(amount) => {
            let mut data = vec![0u8; 165];
            data[64..72].copy_from_slice(&amount.to_le_bytes());
            Box::leak(data.into_boxed_slice())
        }
        None => Box::leak(vec![0u8; 0].into_boxed_slice()),
    };
    AccountInfo::new(key, false, true, lamports, data, owner, false)
}

#[test]
fn close_account_to_a_different_destination_succeeds_when_empty() {
    let src = account(1, Some(0));
    let dst = account(2, None);
    let authority = account(3, None);
    assert_eq!(spl_close_account(&src, &dst, &authority), Ok(()));
}

#[test]
fn close_account_to_itself_is_rejected() {
    let src = account(1, Some(0));
    let authority = account(3, None);
    assert_eq!(
        spl_close_account(&src, &src.clone(), &authority),
        Err(ProgramError::InvalidAccountData)
    );
}

#[test]
fn close_account_with_a_balance_is_rejected() {
    let src = account(1, Some(1));
    let dst = account(2, None);
    let authority = account(3, None);
    assert_eq!(
        spl_close_account(&src, &dst, &authority),
        Err(ProgramError::InvalidAccountData)
    );
}
