package booking

fun callsEverywhere(repo: Repo, a: Int, b: Int) {
    repo.save(a, b)
    k(1) { g(3) }
}
